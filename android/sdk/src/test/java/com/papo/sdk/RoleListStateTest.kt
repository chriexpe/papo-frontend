package com.papo.sdk

import com.papo.sdk.generated.FfiRoleDiff
import com.papo.sdk.generated.FfiRoleLabel
import com.papo.sdk.generated.FfiRoleSnapshot
import com.papo.sdk.generated.FfiRoleUpdate
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class RoleListStateTest {
    private fun role(id: String) = FfiRoleLabel(id, id, null, null)

    @Test
    fun aRoleMadeAfterTheFirstImageArrivesAsAnEdit() {
        val state = RoleListState()
        state.apply(RoleListDelivery.Initial(FfiRoleSnapshot(1uL, 1uL, listOf(role("mods")))))
        state.apply(
            RoleListDelivery.Change(
                FfiRoleUpdate(2uL, 1uL, listOf(FfiRoleDiff.PushBack(role("helpers"))))
            )
        )

        assertEquals(listOf("mods", "helpers"), state.rows.items.map { it.id })
        assertEquals(2uL, state.version)
    }

    @Test
    fun aClosedListIsEmptyAndTakesNoMoreEdits() {
        val state = RoleListState()
        state.apply(RoleListDelivery.Initial(FfiRoleSnapshot(1uL, 1uL, listOf(role("mods")))))
        state.close()
        state.apply(
            RoleListDelivery.Change(
                FfiRoleUpdate(2uL, 1uL, listOf(FfiRoleDiff.PushBack(role("helpers"))))
            )
        )

        assertTrue(state.isClosed)
        assertTrue(state.rows.items.isEmpty())
    }
}
