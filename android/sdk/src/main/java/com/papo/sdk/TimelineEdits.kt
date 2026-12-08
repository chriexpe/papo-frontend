package com.papo.sdk

import com.papo.sdk.generated.FfiTimelineDiff
import com.papo.sdk.generated.FfiTimelineItem

/** Applies the SDK-provided FfiTimelineItem edit without recomputing order or identity. */
fun FfiTimelineDiff.asListEdit(): SdkListEdit<FfiTimelineItem> =
    when (this) {
        is FfiTimelineDiff.Append -> SdkListEdit.Append(values)
        FfiTimelineDiff.Clear -> SdkListEdit.Clear
        is FfiTimelineDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiTimelineDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiTimelineDiff.PopFront -> SdkListEdit.PopFront
        FfiTimelineDiff.PopBack -> SdkListEdit.PopBack
        is FfiTimelineDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiTimelineDiff.Set -> SdkListEdit.Set(index, value)
        is FfiTimelineDiff.Remove -> SdkListEdit.Remove(index)
        is FfiTimelineDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiTimelineDiff.Reset -> SdkListEdit.Reset(values)
    }
