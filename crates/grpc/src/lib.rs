//! The gRPC surface the Studio app talks to.

pub mod service;

pub mod pb {
    tonic::include_proto!("lazypock.studio.v1");
}

pub use service::StudioSvc;
