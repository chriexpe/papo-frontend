//! Concrete foreign list edits; ordered batching and Reset decisions remain with SDK UI.

/// Defines a concrete `UniFFI` enum without introducing a second list or diff algorithm.
macro_rules! define_list_diff {
    ($name:ident, $item:ty) => {
        /// One sequential SDK list edit. Apply all edits in a batch before publishing its stamp.
        #[derive(Clone, uniffi::Enum)]
        pub enum $name {
            /// Append the supplied items, in order.
            Append {
                /// Items appended in source order.
                values: Vec<$item>,
            },
            /// Remove all items.
            Clear,
            /// Insert at the beginning.
            PushFront {
                /// New first item.
                value: $item,
            },
            /// Insert at the end.
            PushBack {
                /// New last item.
                value: $item,
            },
            /// Remove the first item.
            PopFront,
            /// Remove the last item.
            PopBack,
            /// Insert before this zero-based index.
            Insert {
                /// Position before which this item is inserted.
                index: u64,
                /// New item.
                value: $item,
            },
            /// Replace the item at this zero-based index.
            Set {
                /// Position whose previous item is replaced.
                index: u64,
                /// Complete replacement item.
                value: $item,
            },
            /// Remove the item at this zero-based index.
            Remove {
                /// Position removed from the current intermediate list.
                index: u64,
            },
            /// Keep only this many leading items.
            Truncate {
                /// Number of leading items to retain.
                length: u64,
            },
            /// Replace the whole projection after lag or a new generation.
            Reset {
                /// Complete replacement list, including an empty reset.
                values: Vec<$item>,
            },
        }

        impl $name {
            pub(crate) fn map<T: Clone>(
                diff: eyeball_im::VectorDiff<T>,
                mut map: impl FnMut(T) -> $item,
            ) -> Self {
                match diff {
                    eyeball_im::VectorDiff::Append { values } => Self::Append {
                        values: values.into_iter().map(map).collect(),
                    },
                    eyeball_im::VectorDiff::Clear => Self::Clear,
                    eyeball_im::VectorDiff::PushFront { value } => {
                        Self::PushFront { value: map(value) }
                    }
                    eyeball_im::VectorDiff::PushBack { value } => {
                        Self::PushBack { value: map(value) }
                    }
                    eyeball_im::VectorDiff::PopFront => Self::PopFront,
                    eyeball_im::VectorDiff::PopBack => Self::PopBack,
                    eyeball_im::VectorDiff::Insert { index, value } => Self::Insert {
                        index: index as u64,
                        value: map(value),
                    },
                    eyeball_im::VectorDiff::Set { index, value } => Self::Set {
                        index: index as u64,
                        value: map(value),
                    },
                    eyeball_im::VectorDiff::Remove { index } => Self::Remove {
                        index: index as u64,
                    },
                    eyeball_im::VectorDiff::Truncate { length } => Self::Truncate {
                        length: length as u64,
                    },
                    eyeball_im::VectorDiff::Reset { values } => Self::Reset {
                        values: values.into_iter().map(map).collect(),
                    },
                }
            }
        }
    };
}

pub(crate) use define_list_diff;
