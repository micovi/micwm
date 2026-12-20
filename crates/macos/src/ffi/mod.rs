//! Everything that crosses into C or Objective-C.
//!
//! Each submodule wraps one system API behind safe functions. The rest of the crate
//! contains no `unsafe`.

pub mod appkit;
pub mod ax;
pub mod border;
pub mod carbon;
pub mod cg;
pub mod display;
pub mod glass;
pub mod onboarding;
pub mod runloop;
pub mod settings;
pub mod shortcuts;
