use j4m_core::Intent;
use j4m_core::snapshot::CreateView;
use j4m_core::test_support::CoreHarness;

use super::main_view;

pub fn dialog(harness: &CoreHarness) -> CreateView {
    main_view(harness)
        .create
        .unwrap_or_else(|| panic!("expected an open dialog"))
}

pub fn type_summary(harness: &CoreHarness, text: &str) {
    harness.send(Intent::SetCreateSummary {
        text: text.to_owned(),
    });
}
