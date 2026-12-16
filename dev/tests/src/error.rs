//! Error tests for Dexcord product crates.

use dexcore::DexResult;

#[test]
fn dex_result_type_alias() {
    let result: DexResult<()> = Ok(());
    assert!(result.is_ok());

    let err_result: DexResult<i32> = Err(dexcore::DexError::internal("test error"));
    assert!(err_result.is_err());
    assert!(err_result.unwrap_err().to_string().contains("test error"));
}
