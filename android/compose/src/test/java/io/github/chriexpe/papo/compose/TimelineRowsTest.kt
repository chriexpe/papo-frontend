package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiHistoryCursor
import com.papo.sdk.generated.FfiHistoryGap
import com.papo.sdk.generated.FfiTimelineDirection
import com.papo.sdk.generated.FfiTimelineItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TimelineRowsTest {
    private val id = "0b6f5f8e-2a3c-4d1e-9f00-1234567890ab"

    @Test
    fun onlyBackendMessageRowsCountAsReadable() {
        assertTrue(isMessageKey(id))
        listOf(
                rowKey(FfiTimelineItem.Date(20_000, id)),
                rowKey(FfiTimelineItem.Unread(id)),
                rowKey(FfiTimelineItem.Loading(FfiTimelineDirection.OLDER)),
                rowKey(FfiTimelineItem.Loading(FfiTimelineDirection.NEWER)),
                rowKey(
                    FfiTimelineItem.Gap(
                        FfiHistoryGap(
                            FfiHistoryCursor("2026-01-01T00:00:00Z", id),
                            FfiTimelineDirection.OLDER,
                        )
                    )
                ),
                "empty",
                "echo/$id",
            )
            .forEach { assertFalse(it, isMessageKey(it)) }
    }

    @Test
    fun rowKeysFollowTheSdkIdentitiesNeverAnIndex() {
        assertEquals("date/$id", rowKey(FfiTimelineItem.Date(1, id)))
        assertEquals("unread", rowKey(FfiTimelineItem.Unread(id)))
        assertEquals(
            "gap/n/$id",
            rowKey(
                FfiTimelineItem.Gap(
                    FfiHistoryGap(
                        FfiHistoryCursor("2026-01-01T00:00:00Z", id),
                        FfiTimelineDirection.NEWER,
                    )
                )
            ),
        )
        assertEquals("loading-older", rowKey(FfiTimelineItem.Loading(FfiTimelineDirection.OLDER)))
    }
}
