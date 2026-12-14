//! ComputePy: the Python subset that Compute programs are written in.
//!
//! This crate holds the compiler and the stackless register-machine interpreter. It has
//! no Minecraft or networking code; the VM host embeds it.

pub mod bytecode;
pub mod compiler;
pub mod fxhash;
pub mod heap;
pub mod syntax;
pub mod value;
pub mod vm;
pub mod wire;

pub use vm::{
    ErrorReport, HostReply, HostRequest, HostValue, ModuleLoader, ModuleSource, Outcome, Vm,
};
