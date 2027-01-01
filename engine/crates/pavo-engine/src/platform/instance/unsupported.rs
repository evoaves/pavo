//! Nền không có cách nào ở đây (web, Android, iOS và các hệ khác): tiến trình nào cũng là bản đầu, và không lần mở nào tới.

use super::{Claim, Instance, InstanceError, Launch};
use crate::runtime::scheduler::Proxy;

#[derive(Debug)]
pub(super) struct Active;

impl Active {
    pub(super) fn attach(&self, _: Proxy) {}

    pub(super) fn take(&self) -> Option<Launch> {
        None
    }
}

pub(super) fn claim(_: &str, _: &Launch) -> Result<Claim, InstanceError> {
    Ok(Claim::First(Instance { active: Active }))
}
