use crate::settings::SettingsView;
use gpui::{AnyElement, Context};
use monocode_core::toolbox::{Permission, TOOLS, ToolKind};

impl SettingsView {
    pub(super) fn tools_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut page = Vec::new();
        for (kind, heading) in [
            (ToolKind::Reads, "Reads"),
            (ToolKind::Shows, "Shows in chat"),
            (ToolKind::Changes, "Changes things"),
        ] {
            let mut rows = Vec::new();
            for tool in TOOLS.iter().filter(|t| t.helps.is_none() && t.kind == kind) {
                let picker = self.segmented(
                    tool.name,
                    tool.title,
                    self.prefs.tool_permission(tool).id(),
                    &[
                        (Permission::Always.id(), "Always"),
                        (Permission::Ask.id(), "Ask"),
                        (Permission::Never.id(), "Never"),
                    ],
                    cx,
                    move |this, value, cx| {
                        this.update(cx, |prefs| {
                            prefs
                                .tool_permissions
                                .insert(tool.name.into(), value.into());
                        })
                    },
                );
                rows.push(self.row(
                    Some(tool.name),
                    rows.is_empty(),
                    tool.title,
                    Some(tool.explanation.into()),
                    vec![picker],
                ));
            }
            if !rows.is_empty() {
                page.push(self.group(None, page.is_empty(), heading, None, None, rows));
            }
        }
        page
    }
}
