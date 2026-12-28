use super::CmdResult;
use crate::feat;

#[tauri::command]
#[specta::specta]
pub async fn run_speed_test(group_name: std::string::String) -> CmdResult<feat::SpeedTestReport> {
    feat::test_current_group(group_name)
        .await
        .map_err(|error| super::CommandFailure::coded("SPEED_TEST_FAILED", error.detail))
}
