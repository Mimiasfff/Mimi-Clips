use crate::account::{HelloAsk, HelloNew, Json};

const NOT_HERE: &str = "Windows Hello only works on Windows. Use another way.";

pub fn ready(_: impl FnOnce() + Send + 'static) -> Option<bool> {
    Some(false)
}

pub fn create(_: &HelloNew) -> Result<Json, String> {
    Err(NOT_HERE.into())
}

pub fn sign(_: &HelloAsk) -> Result<Json, String> {
    Err(NOT_HERE.into())
}
