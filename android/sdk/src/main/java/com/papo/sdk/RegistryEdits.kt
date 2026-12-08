package com.papo.sdk

import com.papo.sdk.generated.FfiAccountDiff
import com.papo.sdk.generated.FfiDirectMessageDiff
import com.papo.sdk.generated.FfiDirectMessageItem
import com.papo.sdk.generated.FfiRemovalDiff
import com.papo.sdk.generated.FfiRemovalJob
import com.papo.sdk.generated.FfiSavedAccount
import com.papo.sdk.generated.FfiSavedServer
import com.papo.sdk.generated.FfiServerDiff

/** Applies the SDK-provided FfiSavedServer edit without recomputing order or identity. */
fun FfiServerDiff.asListEdit(): SdkListEdit<FfiSavedServer> =
    when (this) {
        is FfiServerDiff.Append -> SdkListEdit.Append(values)
        FfiServerDiff.Clear -> SdkListEdit.Clear
        is FfiServerDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiServerDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiServerDiff.PopFront -> SdkListEdit.PopFront
        FfiServerDiff.PopBack -> SdkListEdit.PopBack
        is FfiServerDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiServerDiff.Set -> SdkListEdit.Set(index, value)
        is FfiServerDiff.Remove -> SdkListEdit.Remove(index)
        is FfiServerDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiServerDiff.Reset -> SdkListEdit.Reset(values)
    }

/** Applies the SDK-provided FfiSavedAccount edit without recomputing order or identity. */
fun FfiAccountDiff.asListEdit(): SdkListEdit<FfiSavedAccount> =
    when (this) {
        is FfiAccountDiff.Append -> SdkListEdit.Append(values)
        FfiAccountDiff.Clear -> SdkListEdit.Clear
        is FfiAccountDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiAccountDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiAccountDiff.PopFront -> SdkListEdit.PopFront
        FfiAccountDiff.PopBack -> SdkListEdit.PopBack
        is FfiAccountDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiAccountDiff.Set -> SdkListEdit.Set(index, value)
        is FfiAccountDiff.Remove -> SdkListEdit.Remove(index)
        is FfiAccountDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiAccountDiff.Reset -> SdkListEdit.Reset(values)
    }

/** Applies the SDK-provided FfiRemovalJob edit without recomputing order or identity. */
fun FfiRemovalDiff.asListEdit(): SdkListEdit<FfiRemovalJob> =
    when (this) {
        is FfiRemovalDiff.Append -> SdkListEdit.Append(values)
        FfiRemovalDiff.Clear -> SdkListEdit.Clear
        is FfiRemovalDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiRemovalDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiRemovalDiff.PopFront -> SdkListEdit.PopFront
        FfiRemovalDiff.PopBack -> SdkListEdit.PopBack
        is FfiRemovalDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiRemovalDiff.Set -> SdkListEdit.Set(index, value)
        is FfiRemovalDiff.Remove -> SdkListEdit.Remove(index)
        is FfiRemovalDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiRemovalDiff.Reset -> SdkListEdit.Reset(values)
    }

/** Applies the SDK-provided FfiDirectMessageItem edit without recomputing order or identity. */
fun FfiDirectMessageDiff.asListEdit(): SdkListEdit<FfiDirectMessageItem> =
    when (this) {
        is FfiDirectMessageDiff.Append -> SdkListEdit.Append(values)
        FfiDirectMessageDiff.Clear -> SdkListEdit.Clear
        is FfiDirectMessageDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiDirectMessageDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiDirectMessageDiff.PopFront -> SdkListEdit.PopFront
        FfiDirectMessageDiff.PopBack -> SdkListEdit.PopBack
        is FfiDirectMessageDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiDirectMessageDiff.Set -> SdkListEdit.Set(index, value)
        is FfiDirectMessageDiff.Remove -> SdkListEdit.Remove(index)
        is FfiDirectMessageDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiDirectMessageDiff.Reset -> SdkListEdit.Reset(values)
    }
