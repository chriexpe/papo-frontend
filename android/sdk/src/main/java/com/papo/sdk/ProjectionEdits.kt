package com.papo.sdk

import com.papo.sdk.generated.FfiChannelDiff
import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiMemberDiff
import com.papo.sdk.generated.FfiMemberItem
import com.papo.sdk.generated.FfiProfileDiff
import com.papo.sdk.generated.FfiProfileItem
import com.papo.sdk.generated.FfiRoleDiff
import com.papo.sdk.generated.FfiRoleLabel
import com.papo.sdk.generated.FfiListedMemberDiff
import com.papo.sdk.generated.FfiListedMember

/** Applies the SDK-provided FfiChannelItem edit without recomputing order or identity. */
fun FfiChannelDiff.asListEdit(): SdkListEdit<FfiChannelItem> =
    when (this) {
        is FfiChannelDiff.Append -> SdkListEdit.Append(values)
        FfiChannelDiff.Clear -> SdkListEdit.Clear
        is FfiChannelDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiChannelDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiChannelDiff.PopFront -> SdkListEdit.PopFront
        FfiChannelDiff.PopBack -> SdkListEdit.PopBack
        is FfiChannelDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiChannelDiff.Set -> SdkListEdit.Set(index, value)
        is FfiChannelDiff.Remove -> SdkListEdit.Remove(index)
        is FfiChannelDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiChannelDiff.Reset -> SdkListEdit.Reset(values)
    }

/** Applies the SDK-provided FfiMemberItem edit without recomputing order or identity. */
fun FfiMemberDiff.asListEdit(): SdkListEdit<FfiMemberItem> =
    when (this) {
        is FfiMemberDiff.Append -> SdkListEdit.Append(values)
        FfiMemberDiff.Clear -> SdkListEdit.Clear
        is FfiMemberDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiMemberDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiMemberDiff.PopFront -> SdkListEdit.PopFront
        FfiMemberDiff.PopBack -> SdkListEdit.PopBack
        is FfiMemberDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiMemberDiff.Set -> SdkListEdit.Set(index, value)
        is FfiMemberDiff.Remove -> SdkListEdit.Remove(index)
        is FfiMemberDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiMemberDiff.Reset -> SdkListEdit.Reset(values)
    }

/** Applies the SDK-provided FfiProfileItem edit without recomputing order or identity. */
fun FfiProfileDiff.asListEdit(): SdkListEdit<FfiProfileItem> =
    when (this) {
        is FfiProfileDiff.Append -> SdkListEdit.Append(values)
        FfiProfileDiff.Clear -> SdkListEdit.Clear
        is FfiProfileDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiProfileDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiProfileDiff.PopFront -> SdkListEdit.PopFront
        FfiProfileDiff.PopBack -> SdkListEdit.PopBack
        is FfiProfileDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiProfileDiff.Set -> SdkListEdit.Set(index, value)
        is FfiProfileDiff.Remove -> SdkListEdit.Remove(index)
        is FfiProfileDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiProfileDiff.Reset -> SdkListEdit.Reset(values)
    }

/** Applies the SDK-provided FfiRoleLabel edit without recomputing order or identity. */
fun FfiRoleDiff.asListEdit(): SdkListEdit<FfiRoleLabel> =
    when (this) {
        is FfiRoleDiff.Append -> SdkListEdit.Append(values)
        FfiRoleDiff.Clear -> SdkListEdit.Clear
        is FfiRoleDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiRoleDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiRoleDiff.PopFront -> SdkListEdit.PopFront
        FfiRoleDiff.PopBack -> SdkListEdit.PopBack
        is FfiRoleDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiRoleDiff.Set -> SdkListEdit.Set(index, value)
        is FfiRoleDiff.Remove -> SdkListEdit.Remove(index)
        is FfiRoleDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiRoleDiff.Reset -> SdkListEdit.Reset(values)
    }

/** Applies the SDK-provided FfiListedMember edit without recomputing order or identity. */
fun FfiListedMemberDiff.asListEdit(): SdkListEdit<FfiListedMember> =
    when (this) {
        is FfiListedMemberDiff.Append -> SdkListEdit.Append(values)
        FfiListedMemberDiff.Clear -> SdkListEdit.Clear
        is FfiListedMemberDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiListedMemberDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiListedMemberDiff.PopFront -> SdkListEdit.PopFront
        FfiListedMemberDiff.PopBack -> SdkListEdit.PopBack
        is FfiListedMemberDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiListedMemberDiff.Set -> SdkListEdit.Set(index, value)
        is FfiListedMemberDiff.Remove -> SdkListEdit.Remove(index)
        is FfiListedMemberDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiListedMemberDiff.Reset -> SdkListEdit.Reset(values)
    }
