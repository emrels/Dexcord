//! A plugin's menu: what it may hold.

use crate::{DexError, DexResult};
use serde::{Deserialize, Serialize};

const MAX_MENU_NODES: usize = 64;
const MAX_MENU_DEPTH: usize = 4;
/// Longest line of text in a menu.
const MAX_MENU_TEXT: usize = 100;
const MAX_SPACE: f32 = 32.0;

/// A plugin's menu, open beside one of its title bar buttons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Popup {
    /// Tells one opening from the next.
    pub opened: u64,
    /// The button it opened from.
    pub anchor: u64,
    pub content: PopupNode,
}

/// Something in a menu. A column stacks its children, a row sets them side by
/// side; neither spaces them unless told.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PopupNode {
    Column {
        #[serde(default)]
        gap: Option<f32>,
        #[serde(default)]
        padding: Option<f32>,
        children: Vec<PopupNode>,
    },
    Row {
        #[serde(default)]
        gap: Option<f32>,
        #[serde(default)]
        padding: Option<f32>,
        children: Vec<PopupNode>,
    },
    Text {
        text: String,
    },
    Button {
        id: u64,
        label: String,
    },
    Toggle {
        id: u64,
        label: String,
        on: bool,
    },
    Divider {},
}

pub(super) fn check_node(node: &PopupNode, depth: usize, count: &mut usize) -> DexResult<()> {
    let refuse = |why: &str| Err(DexError::plugin(format!("Scene refused: {why}")));
    *count += 1;
    if depth > MAX_MENU_DEPTH || *count > MAX_MENU_NODES {
        return refuse("a menu has at most 64 nodes, 4 deep");
    }
    match node {
        PopupNode::Column {
            gap,
            padding,
            children,
        }
        | PopupNode::Row {
            gap,
            padding,
            children,
        } => {
            for space in [gap, padding].into_iter().flatten() {
                if !(0.0..=MAX_SPACE).contains(space) {
                    return refuse("gap and padding are 0 to 32");
                }
            }
            for child in children {
                check_node(child, depth + 1, count)?;
            }
        }
        PopupNode::Text { text }
        | PopupNode::Button { label: text, .. }
        | PopupNode::Toggle { label: text, .. } => {
            if text.chars().count() > MAX_MENU_TEXT {
                return refuse("a line in a menu is over 100 characters");
            }
        }
        PopupNode::Divider {} => {}
    }
    Ok(())
}
