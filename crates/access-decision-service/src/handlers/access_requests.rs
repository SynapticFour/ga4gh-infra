// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use ga4gh_types::{AccessRequest, CreateAccessRequestBody};
use tracing::instrument;
use uuid::Uuid;

use crate::app::AppState;
use crate::auth::RequireResearcher;
use crate::duo::evaluate_request;
use crate::error::AdsError;
use ga4gh_types::{is_permission, DuoCode, DuoEvaluateRequest, DuoEvaluationResult};

/// Shortest justification a committee can work with. Not a quality bar -- nothing can
/// measure that -- but it stops the empty box and the single word, which is what the
/// survey's 71% describes.
const MIN_JUSTIFICATION_CHARS: usize = 40;

#[instrument(skip(state, body))]
pub async fn create_access_request(
    State(state): State<Arc<AppState>>,
    RequireResearcher(caller): RequireResearcher,
    Json(body): Json<CreateAccessRequestBody>,
) -> Result<Json<AccessRequest>, AdsError> {
    if body.researcher_id != caller.sub {
        return Err(AdsError::Forbidden);
    }

    // A data access committee's most common bottleneck is a request it cannot answer.
    // In a global survey of DAC members, 71% named missing or incomplete information in
    // the request as their top obstacle -- ahead of verifying the researcher (34%) and
    // the institution (23%), both of which a Passport answers for us already. Ours let a
    // researcher submit no reason at all, because justification was Option<String>: the
    // one field a committee cannot do without was the one field nobody had to fill in.
    check_justification(body.justification.as_deref())?;

    let project = state.store.get_project(body.project_id).await?;
    check_project_codes(&project.duo_codes)?;

    let evaluation = evaluate_request(
        &state.store,
        &DuoEvaluateRequest {
            dataset_duo: vec![],
            dataset_id: Some(body.dataset_id),
            project_duo: vec![],
            project_id: Some(body.project_id),
            auto_approve_threshold: None,
        },
    )
    .await?;

    // The rules have already been applied at this point. Storing a request whose purpose
    // the dataset's own terms forbid queues work that can only end in a refusal, and the
    // researcher learns weeks later what the service could tell them now. Refusing here
    // names the terms their project does not satisfy, so the next request is answerable.
    // A committee keeps every decision that is theirs to make: this one was not. A missing
    // modifier (NPU, IRB, ...) is theirs, so such a request is stored and stays pending.
    if let Some(refusal) = refusal_for(&evaluation) {
        return Err(refusal);
    }

    let request = state
        .store
        .create_access_request(&body, Some(evaluation))
        .await?;
    Ok(Json(request))
}

#[instrument(skip(state))]
pub async fn get_access_request(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    RequireResearcher(caller): RequireResearcher,
) -> Result<Json<AccessRequest>, AdsError> {
    let request = state.store.get_access_request(id).await?;
    if request.researcher_id != caller.sub {
        return Err(AdsError::Forbidden);
    }
    Ok(Json(request))
}

/// Is this request one a committee can act on at all?
fn check_justification(raw: Option<&str>) -> Result<(), AdsError> {
    let justification = raw.unwrap_or("").trim();
    if justification.chars().count() < MIN_JUSTIFICATION_CHARS {
        return Err(AdsError::BadRequest(format!(
            "justification is required and must say why this project needs this dataset \
             (at least {MIN_JUSTIFICATION_CHARS} characters); a committee cannot decide \
             on a request that does not state its purpose"
        )));
    }
    Ok(())
}

/// A project that declares no intended use cannot be compared with any dataset.
fn check_project_codes(codes: &[DuoCode]) -> Result<(), AdsError> {
    if codes.is_empty() {
        return Err(AdsError::BadRequest(
            "this project declares no intended use; add its DUO codes (for example HMB) \
             and submit the request again"
                .to_string(),
        ));
    }
    Ok(())
}

/// The refusal for a request whose purpose the dataset's own terms already forbid, naming
/// the terms. Only an unsatisfied permission is refused. Unsatisfied modifiers are recorded
/// in the evaluation and left to the committee.
fn refusal_for(evaluation: &DuoEvaluationResult) -> Option<AdsError> {
    let unsatisfied = evaluation
        .missing_codes
        .iter()
        .filter(|code| is_permission(**code))
        .map(|code| code.to_string())
        .collect::<Vec<_>>();
    if unsatisfied.is_empty() {
        return None;
    }
    Some(AdsError::BadRequest(format!(
        "this dataset's data use terms do not permit this project's purpose. \
         The project does not satisfy: {}.",
        unsatisfied.join(", ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ga4gh_types::DuoCode;

    fn message(err: AdsError) -> String {
        match err {
            AdsError::BadRequest(message) => message,
            other => panic!("expected a bad request, got {other:?}"),
        }
    }

    #[test]
    fn a_request_without_a_reason_is_refused() {
        assert!(check_justification(None).is_err());
        assert!(check_justification(Some("")).is_err());
        assert!(check_justification(Some("   \n\t  ")).is_err());
        assert!(check_justification(Some("research")).is_err());
    }

    #[test]
    fn the_refusal_says_what_is_missing() {
        let message = message(check_justification(None).unwrap_err());
        assert!(message.contains("required"), "{message}");
        assert!(
            message.contains("why this project needs this dataset"),
            "{message}"
        );
    }

    #[test]
    fn a_reason_of_substance_passes() {
        let reason = "We are replicating the 2024 cohort analysis of early-onset cardiomyopathy.";
        assert!(reason.chars().count() >= MIN_JUSTIFICATION_CHARS);
        assert!(check_justification(Some(reason)).is_ok());
    }

    #[test]
    fn a_compatible_evaluation_is_not_refused() {
        let evaluation = DuoEvaluationResult {
            compatible: true,
            score: 100,
            auto_approvable: true,
            reason: "compatible".into(),
            matched_codes: vec![DuoCode::Gru],
            missing_codes: vec![],
            procedural_modifiers: vec![],
        };
        assert!(refusal_for(&evaluation).is_none());
    }

    #[test]
    fn an_impossible_request_is_refused_and_names_the_terms() {
        let evaluation = DuoEvaluationResult {
            compatible: false,
            score: 0,
            auto_approvable: false,
            reason: "project purpose is not permitted".into(),
            matched_codes: vec![],
            missing_codes: vec![DuoCode::Hmb, DuoCode::Ds],
            procedural_modifiers: vec![],
        };
        let message = message(refusal_for(&evaluation).expect("must refuse"));
        assert!(message.contains("HMB"), "{message}");
        assert!(message.contains("DS"), "{message}");
    }

    #[test]
    fn a_missing_modifier_is_left_to_the_committee() {
        let evaluation = ga4gh_types::evaluate_duo_codes(
            &[DuoCode::Gru, DuoCode::Npu, DuoCode::Irb],
            &[DuoCode::Hmb],
            100,
        );
        assert!(refusal_for(&evaluation).is_none());
        // Stored as pending: never approved without the committee.
        assert!(!evaluation.auto_approvable);
        assert_eq!(evaluation.missing_codes, vec![DuoCode::Npu, DuoCode::Irb]);
    }

    #[test]
    fn a_forbidden_purpose_is_refused_and_only_permissions_are_named() {
        let evaluation =
            ga4gh_types::evaluate_duo_codes(&[DuoCode::Hmb, DuoCode::Npu], &[DuoCode::Gru], 100);
        let message = message(refusal_for(&evaluation).expect("must refuse"));
        assert!(message.contains("HMB"), "{message}");
        assert!(!message.contains("NPU"), "{message}");
    }

    #[test]
    fn a_project_without_codes_is_told_what_to_add() {
        let message = message(check_project_codes(&[]).unwrap_err());
        assert!(message.contains("DUO codes"), "{message}");
        assert!(check_project_codes(&[DuoCode::Hmb]).is_ok());
    }
}
