pub mod comments;
pub mod diff;
pub mod edits;
pub mod entry_list;
pub mod patcher;
pub mod picks;
pub mod saves;
pub mod transaction;

pub use comments::{
    COMMENT_OUTCOMES, CommentChange, CommentEditor, CommentEntry, CommentList, Snapshot,
};
pub use diff::{CauseDiff, ChangeEntry, ChangeTarget, DeckDiff, DiffCommand, Differ, ItemDiff, SlideDiff};
pub use edits::PageEdits;
pub use entry_list::EntryList;
pub use patcher::{
    FormatRange, ListEntry, PatchError, Patched, Patcher, SlideMove, TextFormat, ValueEdit,
    keep_line_endings,
};
pub use picks::{PickChange, PickEditor, PickList, PickUndo};
pub use saves::{SaveBox, SavePart, SaveRequest, SaveStatus, Saves};
pub use transaction::{FileTransaction, files_gate};
