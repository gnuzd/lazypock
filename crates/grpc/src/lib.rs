//! The gRPC surface the Studio app talks to.

pub mod logs;
pub mod service;

pub mod pb {
    tonic::include_proto!("lazypock.studio.v1");
}

pub use logs::Logs;
pub use service::StudioSvc;
