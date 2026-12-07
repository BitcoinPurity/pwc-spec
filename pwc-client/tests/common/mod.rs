#![allow(dead_code)]

pub mod fake_provider;
pub mod fixtures;
pub mod schema;
// The relay of the Provider's tests, and their REMOTE Client, which the tests here use in the other role.
#[path = "../../../pwc-provider/tests/common/remote.rs"]
pub mod remote;
