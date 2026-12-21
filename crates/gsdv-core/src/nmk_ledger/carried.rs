//! Types v2 keeps unchanged from v1, under their v2 names. They stay defined once, in
//! `nmk_model`, until P2 removes v1 and moves them here; e.g. `Review` is `NmkReview`.
pub use crate::nmk_model::{
    LaneKey, NmkDelivery as Delivery, NmkEnvironmentPause as EnvironmentPause,
    NmkIntegrated as Integrated, NmkIntegration as Integration, NmkLane as Lane,
    NmkMergeStatus as MergeStatus, NmkReview as Review, NmkReviewStatus as ReviewStatus,
    NmkSpecReference as SpecReference, NmkSpecSnapshot as SpecSnapshot,
};
