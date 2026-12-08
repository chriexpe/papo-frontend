package com.papo.sdk

import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Test

class SdkListTest {
    private class Item(val id: Int)

    @Test
    fun prependAndSelectiveEditPreserveUnchangedNativeIdentity() {
        val first = Item(30)
        val anchor = Item(40)
        val list = SdkList<Item>()
        list.reset(listOf(first, anchor))
        list.apply(
            listOf(
                SdkListEdit.PushFront(Item(20)),
                SdkListEdit.PushFront(Item(10)),
                SdkListEdit.Set(2uL, Item(30)),
            )
        ) {
            it
        }
        assertEquals(listOf(10, 20, 30, 40), list.items.map { it.id })
        assertSame(anchor, list.items[3])
    }

    @Test
    fun malformedBatchCannotPublishItsEarlierPartialChanges() {
        val kept = Item(1)
        val list = SdkList<Item>()
        list.reset(listOf(kept))
        assertThrows(SdkListException.IndexOverflow::class.java) {
            list.apply(listOf(SdkListEdit.PushBack(Item(2)), SdkListEdit.Remove(ULong.MAX_VALUE))) {
                it
            }
        }
        assertEquals(1, list.items.size)
        assertSame(kept, list.items.single())
    }

    @Test
    fun overflowResetAndItsFollowingEditsAreOneUsableBatch() {
        val list = SdkList<Item>()
        list.reset(listOf(Item(1)))
        val anchor = Item(10)
        list.apply(
            listOf(
                SdkListEdit.Reset(listOf(anchor, Item(11), Item(12))),
                SdkListEdit.Truncate(2uL),
                SdkListEdit.PushBack(Item(13)),
            )
        ) {
            it
        }
        assertEquals(listOf(10, 11, 13), list.items.map { it.id })
        assertSame(anchor, list.items.first())
    }

    @Test
    fun unsignedIndicesCannotBecomeSignedJvmPositions() {
        assertEquals(Int.MAX_VALUE, Int.MAX_VALUE.toULong().listIndex(Int.MAX_VALUE, true))
        assertThrows(SdkListException.IndexOverflow::class.java) {
            ULong.MAX_VALUE.listIndex(3, insertion = true)
        }
        assertThrows(SdkListException.IndexOutOfBounds::class.java) {
            3uL.listIndex(3, insertion = false)
        }
        assertEquals(3, 3uL.listIndex(3, insertion = true))
    }
}
