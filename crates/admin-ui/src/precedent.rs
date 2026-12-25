// SPDX-License-Identifier: Apache-2.0
//! What this committee decided last time on the same dataset.
//!
//! A survey of 35 members of data access committees named differing interpretations of the
//! same terms as a bottleneck for 29% of them, and 71% asked for tooling that makes their
//! decisions more consistent. A reviewer opening the queue could see the terms and the
//! submission-time evaluation, but nothing about how this committee had answered the same
//! question before -- so consistency depended on whoever happened to remember.
//!
//! Decisions on one dataset are decisions on one set of terms, so the dataset is the key.
//! This reads the requests the queue already fetched; it asks the service for nothing and
//! invents nothing. Where the earlier decisions disagree with each other it says so,
//! because a split precedent is the thing a reviewer most needs to see before adding to it.

use ga4gh_types::ads::{AccessRequest, AccessRequestStatus};
use uuid::Uuid;

/// How the earlier requests for one dataset were resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Precedent {
    pub approved: usize,
    pub rejected: usize,
}

impl Precedent {
    /// No earlier decision stands on this dataset.
    pub fn is_first(&self) -> bool {
        self.approved == 0 && self.rejected == 0
    }

    /// Earlier decisions on the same dataset went both ways.
    pub fn is_split(&self) -> bool {
        self.approved > 0 && self.rejected > 0
    }

    /// One line for the reviewer, in the committee's own terms.
    ///
    /// It never reads as advice. A split says so first, because the useful fact there is
    /// the disagreement, not the tally.
    pub fn summary(&self) -> String {
        if self.is_first() {
            return "First decision on this dataset".to_string();
        }
        if self.is_split() {
            return format!(
                "Earlier decisions here disagree: {} approved, {} rejected",
                self.approved, self.rejected
            );
        }
        if self.rejected == 0 {
            return match self.approved {
                1 => "1 earlier request here was approved".to_string(),
                n => format!("{n} earlier requests here were approved"),
            };
        }
        match self.rejected {
            1 => "1 earlier request here was rejected".to_string(),
            n => format!("{n} earlier requests here were rejected"),
        }
    }
}

/// Count how the committee resolved earlier requests for the same dataset.
///
/// Only decisions that were actually made count: pending and escalated requests are open
/// questions, not precedent, and the request being reviewed never counts as its own.
pub fn precedent_for(request: &AccessRequest, all: &[AccessRequest]) -> Precedent {
    let mut precedent = Precedent::default();
    for other in all {
        if other.id == request.id || other.dataset_id != request.dataset_id {
            continue;
        }
        if other.created_at > request.created_at {
            continue;
        }
        match other.status {
            AccessRequestStatus::Approved => precedent.approved += 1,
            AccessRequestStatus::Rejected => precedent.rejected += 1,
            _ => {}
        }
    }
    precedent
}

/// The dataset a precedent was counted for, for callers that group by it.
pub fn dataset_of(request: &AccessRequest) -> Uuid {
    request.dataset_id
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Utc};
    use ga4gh_types::ads::AccessRequestStatus;

    fn request(dataset: Uuid, status: AccessRequestStatus, age_hours: i64) -> AccessRequest {
        AccessRequest {
            id: Uuid::new_v4(),
            researcher_id: "someone".into(),
            dataset_id: dataset,
            project_id: Uuid::new_v4(),
            status,
            justification: None,
            duo_evaluation: None,
            dac_group: None,
            created_at: Utc::now() - Duration::hours(age_hours),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn a_dataset_nobody_has_decided_on_says_so() {
        let dataset = Uuid::new_v4();
        let open = request(dataset, AccessRequestStatus::Pending, 0);
        let p = precedent_for(&open, std::slice::from_ref(&open));
        assert!(p.is_first());
        assert_eq!(p.summary(), "First decision on this dataset");
    }

    #[test]
    fn counts_only_decisions_that_were_actually_made() {
        let dataset = Uuid::new_v4();
        let open = request(dataset, AccessRequestStatus::Pending, 0);
        let all = vec![
            open.clone(),
            request(dataset, AccessRequestStatus::Approved, 10),
            request(dataset, AccessRequestStatus::Pending, 9),
            request(dataset, AccessRequestStatus::Escalated, 8),
        ];
        let p = precedent_for(&open, &all);
        assert_eq!(
            p,
            Precedent {
                approved: 1,
                rejected: 0
            }
        );
    }

    #[test]
    fn a_request_is_never_its_own_precedent() {
        let dataset = Uuid::new_v4();
        let decided = request(dataset, AccessRequestStatus::Approved, 0);
        let p = precedent_for(&decided, std::slice::from_ref(&decided));
        assert!(p.is_first());
    }

    #[test]
    fn another_datasets_decisions_are_another_datasets_terms() {
        let here = Uuid::new_v4();
        let elsewhere = Uuid::new_v4();
        let open = request(here, AccessRequestStatus::Pending, 0);
        let all = vec![
            open.clone(),
            request(elsewhere, AccessRequestStatus::Approved, 10),
            request(elsewhere, AccessRequestStatus::Rejected, 9),
        ];
        assert!(precedent_for(&open, &all).is_first());
    }

    #[test]
    fn says_plainly_when_the_earlier_decisions_disagree() {
        let dataset = Uuid::new_v4();
        let open = request(dataset, AccessRequestStatus::Pending, 0);
        let all = vec![
            open.clone(),
            request(dataset, AccessRequestStatus::Approved, 12),
            request(dataset, AccessRequestStatus::Approved, 11),
            request(dataset, AccessRequestStatus::Rejected, 10),
        ];
        let p = precedent_for(&open, &all);
        assert!(p.is_split());
        assert_eq!(
            p.summary(),
            "Earlier decisions here disagree: 2 approved, 1 rejected"
        );
    }

    #[test]
    fn a_decision_taken_later_is_not_a_precedent_for_an_earlier_request() {
        let dataset = Uuid::new_v4();
        let open = request(dataset, AccessRequestStatus::Pending, 10);
        let all = vec![
            open.clone(),
            request(dataset, AccessRequestStatus::Approved, 1),
        ];
        assert!(precedent_for(&open, &all).is_first());
    }

    #[test]
    fn counts_read_as_one_or_many_without_reading_as_advice() {
        let dataset = Uuid::new_v4();
        let open = request(dataset, AccessRequestStatus::Pending, 0);
        let one = vec![
            open.clone(),
            request(dataset, AccessRequestStatus::Approved, 5),
        ];
        assert_eq!(
            precedent_for(&open, &one).summary(),
            "1 earlier request here was approved"
        );
        let many = vec![
            open.clone(),
            request(dataset, AccessRequestStatus::Rejected, 5),
            request(dataset, AccessRequestStatus::Rejected, 4),
        ];
        assert_eq!(
            precedent_for(&open, &many).summary(),
            "2 earlier requests here were rejected"
        );
    }
}
