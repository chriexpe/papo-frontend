package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch

/** Native click admission only. Shared reactions owns coalescing, totals and durable recovery. */
internal class SdkReactionActions(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var failure by mutableStateOf<Int?>(null)
        private set

    private val busy = mutableStateMapOf<Pair<String, FfiReactionEmoji>, Boolean>()
    private val uncertain = mutableMapOf<Pair<String, FfiReactionEmoji>, String>()
    private val dropping = mutableSetOf<String>()
    private var lastTarget: String? = null

    fun dismissFailure() {
        failure = null
    }

    /**
     * Desktop shell/activity.rs drop_unresolved: report refusal, discard selected failed intents,
     * and never resend a reaction. The selection itself is the existing SDK helper's policy.
     */
    fun observeUnresolved(visibleChannel: String?) {
        if (owner.isRetiring) return
        viewModelScope.launch {
            try {
                owner.session.outgoing().use { outgoing ->
                    val unresolved = outgoing.unresolvedReactions()
                    dropping.retainAll(unresolved.map { it.id }.toSet())
                    val fresh = unresolved.filter { dropping.add(it.id) }
                    if (fresh.any { it.channelId == (visibleChannel ?: lastTarget) })
                        failure = R.string.sdk_reaction_failed
                    for (operation in fresh) outgoing.discard(operation.id)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                failure = R.string.sdk_reaction_failed
            }
        }
    }

    fun toggle(message: FfiMessage, emoji: FfiReactionEmoji) {
        val view = message.snapshot()
        val channel = view.channelId ?: return
        val id = view.id ?: return
        val key = id to emoji
        if (owner.isRetiring || busy[key] == true) return
        busy[key] = true
        lastTarget = channel
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            var admission: String? = null
            try {
                uncertain[key]?.let { original ->
                    val outcome = owner.session.outgoing().use { it.reconcileAdmission(original) }
                    uncertain.remove(key)
                    if (outcome == FfiAdmissionOutcome.ADMITTED) return@launch
                    // This click checked the prior attempt; it never also sends a replacement.
                    failure = R.string.sdk_reaction_failed
                    return@launch
                }
                val facts = owner.session.messagePresentation(message, null)
                val existing = facts.reactions.firstOrNull { it.emoji == emoji }
                if (!facts.actions.react || existing?.canToggle == false) return@launch
                val local = UUID.randomUUID().toString()
                admission = local
                owner.session.reactions().use {
                    it.set(
                        FfiReactionIntent(
                            channel,
                            FfiMessageTarget.Remote(id),
                            emoji,
                            existing?.mine != true,
                            local,
                            nowMicros(),
                        )
                    )
                }
            } catch (cancelled: CancellationException) {
                admission?.let { uncertain[key] = it }
                throw cancelled
            } catch (_: Exception) {
                val local = admission
                failure = R.string.sdk_reaction_failed
                if (local != null) {
                    uncertain[key] = local
                    try {
                        val outcome = owner.session.outgoing().use { it.reconcileAdmission(local) }
                        uncertain.remove(key)
                        if (outcome == FfiAdmissionOutcome.ADMITTED) failure = null
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        failure = R.string.sdk_message_outcome_unknown
                    }
                }
            } finally {
                busy.remove(key)
            }
        }
    }
}

/** The original delete confirmation retains its admission ID or moderator uncertainty. */
internal class SdkDeleteMessageState(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var busy by mutableStateOf(false)
        private set

    var error by mutableStateOf<Int?>(null)
        private set

    var localId by mutableStateOf<String?>(null)
        private set

    var uncertain by mutableStateOf(false)
        private set

    var completed by mutableIntStateOf(0)
        private set

    fun confirm(message: FfiMessage, pinned: Boolean?) {
        if (busy || uncertain || owner.isRetiring) return
        val view = message.snapshot()
        val channel = view.channelId ?: return
        val id = view.id ?: return
        busy = true
        error = null
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            var saved = false
            try {
                localId?.let { original ->
                    when (owner.session.outgoing().use { it.reconcileAdmission(original) }) {
                        FfiAdmissionOutcome.ADMITTED -> {
                            localId = null
                            completed++
                        }
                        FfiAdmissionOutcome.NOT_ADMITTED -> {
                            localId = null
                            error = R.string.delete_message_failed
                        }
                    }
                    return@launch
                }
                when (owner.session.messagePresentation(message, pinned).actions.delete) {
                    FfiDeleteAs.AUTHOR -> {
                        val local = UUID.randomUUID().toString()
                        localId = local
                        owner.session.outgoing().use {
                            it.enqueue(
                                channel,
                                local,
                                FfiOperationKind.Delete(FfiMessageTarget.Remote(id)),
                                nowMicros(),
                            )
                        }
                        localId = null
                        completed++
                    }
                    FfiDeleteAs.MODERATOR -> {
                        val receipt =
                            owner.session.operations().use { it.moderateDeleteMessage(channel, id) }
                        receipt.context.use {
                            if (receipt.kind != FfiOperationResultKind.ACKNOWLEDGED)
                                throw FfiOperationException.InvalidData()
                            saved = true
                            completed++
                            it.validate()
                        }
                    }
                    else -> error = R.string.delete_message_failed
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (!saved) {
                    uncertain = failure is FfiOperationException.Unknown
                    error =
                        if (uncertain || localId != null) R.string.sdk_message_outcome_unknown
                        else R.string.delete_message_failed
                }
            } finally {
                busy = false
            }
        }
    }
}
