//! What the host changes of the menu while Discord runs.

use super::{request_frame, STATE};
use crate::ui::consent::ConsentRequest;
use crate::ui::menu::PluginRow;

/// Show `plugins` in the menu and ask the user `questions`. Nothing before the
/// menu is installed.
pub fn update(plugins: Vec<PluginRow>, questions: Vec<ConsentRequest>) {
    let Some(state) = STATE.get() else {
        return;
    };
    {
        let mut state = state.lock();
        state.menu.set_rows(plugins);
        state.menu.ask(questions);
    }
    request_frame();
}
