//! The ray tracer. Task 3: geometry core (rays, spans, shape intersection).

pub mod noise;
pub mod pattern;
pub mod ray;
pub mod shapes;
pub mod sky;

pub use ray::{Hit, Ray, Span};
pub use shapes::{Prepared, bound, first_hit, intersect};
