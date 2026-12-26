use std::collections::HashMap;

use askama::Template;
use askama_axum::IntoResponse;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, Response};
use axum::Form;
use ga4gh_types::{
    is_permission, AccessRequest, AccessRequestStatus, Dataset, DuoEvaluationResult,
    ResearchProject,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::datetime::FormattedDateTime;
use crate::entity::EntityRef;
use crate::handlers::{is_htmx, render_layout, SharedState};
use crate::roles::operator_dac_groups;
use crate::session::RequireAuth;
use tracing::info;

#[derive(Template)]
#[template(path = "dac/queue_page.html")]
pub struct QueuePageInner {
    pub degraded: bool,
    pub initial_html: String,
}

#[derive(Template)]
#[template(path = "dac/queue_partial.html")]
pub struct QueuePartial {
    pub requests: Vec<QueueRow>,
    pub degraded: bool,
    pub message: Option<String>,
}

#[derive(Template)]
#[template(path = "dac/queue_row.html")]
pub struct QueueRowTemplate {
    pub row: QueueRow,
}

pub struct QueueRow {
    pub id: String,
    pub requester: String,
    pub dataset: EntityRef,
    pub project: EntityRef,
    pub dac_group: String,
    pub status: String,
    pub duo_summary: String,
    pub duo_compatible: bool,
    pub submitted: FormattedDateTime,
    pub resolved: bool,
    /// How this committee resolved earlier requests on the same dataset.
    pub precedent: String,
    /// Those earlier decisions went both ways, which is worth seeing before adding to them.
    pub precedent_split: bool,
    /// Nobody has decided on this dataset yet.
    pub precedent_first: bool,
}

fn status_label(status: AccessRequestStatus) -> &'static str {
    match status {
        AccessRequestStatus::Pending => "Pending",
        AccessRequestStatus::Approved => "Approved",
        AccessRequestStatus::Rejected => "Rejected",
        AccessRequestStatus::Escalated => "Escalated",
        _ => "Unknown",
    }
}

fn duo_display(eval: Option<&DuoEvaluationResult>) -> (String, bool) {
    match eval {
        Some(e) if e.compatible => (format!("Compatible — score {}/100", e.score), true),
        Some(e) if e.missing_codes.is_empty() => {
            (format!("Incompatible — score {}/100", e.score), false)
        }
        // The score only counts permissions, so a request that lacks a modifier has 100.
        // Name the codes instead: they are what the committee has to judge.
        Some(e) => {
            let missing = e
                .missing_codes
                .iter()
                .map(|code| code.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            if e.missing_codes.iter().any(|code| is_permission(*code)) {
                (format!("Purpose not permitted — missing: {missing}"), false)
            } else {
                (format!("For the committee — missing: {missing}"), false)
            }
        }
        None => ("Not evaluated".into(), false),
    }
}

fn dac_groups_for(auth: &RequireAuth, state: &SharedState) -> Option<Vec<String>> {
    operator_dac_groups(
        &auth.0,
        &state.config.admin_claim_value,
        &state.config.dac_operator_groups,
    )
}

async fn lookup_maps(
    state: &SharedState,
    groups: Option<&[String]>,
) -> (HashMap<Uuid, Dataset>, HashMap<Uuid, ResearchProject>) {
    let datasets = state
        .clients
        .ads_list_datasets(groups)
        .await
        .unwrap_or_default();
    let projects = state.clients.ads_list_projects().await.unwrap_or_default();
    let dataset_map = datasets.into_iter().map(|d| (d.id, d)).collect();
    let project_map = projects.into_iter().map(|p| (p.id, p)).collect();
    (dataset_map, project_map)
}

fn build_queue_row(
    request: &AccessRequest,
    datasets: &HashMap<Uuid, Dataset>,
    projects: &HashMap<Uuid, ResearchProject>,
    all_requests: &[AccessRequest],
) -> QueueRow {
    let precedent = crate::precedent::precedent_for(request, all_requests);
    let dataset_refs: HashMap<Uuid, &Dataset> = datasets.iter().map(|(k, v)| (*k, v)).collect();
    let project_refs: HashMap<Uuid, &ResearchProject> =
        projects.iter().map(|(k, v)| (*k, v)).collect();
    let (duo_summary, duo_compatible) = duo_display(request.duo_evaluation.as_ref());
    let resolved = !matches!(
        request.status,
        AccessRequestStatus::Pending | AccessRequestStatus::Escalated
    );
    QueueRow {
        id: request.id.to_string(),
        requester: request.researcher_id.clone(),
        dataset: EntityRef::dataset(request.dataset_id, &dataset_refs),
        project: EntityRef::project(request.project_id, &project_refs),
        dac_group: request.dac_group.clone().unwrap_or_else(|| "—".into()),
        status: status_label(request.status).to_string(),
        duo_summary,
        duo_compatible,
        submitted: FormattedDateTime::from_utc(request.created_at),
        resolved,
        precedent: precedent.summary(),
        precedent_split: precedent.is_split(),
        precedent_first: precedent.is_first(),
    }
}

async fn build_queue_rows(
    state: &SharedState,
    groups: Option<&[String]>,
    requests: &[AccessRequest],
) -> Vec<QueueRow> {
    let (datasets, projects) = lookup_maps(state, groups).await;
    requests
        .iter()
        .map(|r| build_queue_row(r, &datasets, &projects, requests))
        .collect()
}

#[derive(Debug, Deserialize)]
pub struct DacActionForm {
    pub reason: Option<String>,
}

async fn render_queue_partial(
    state: &SharedState,
    groups: Option<&[String]>,
    requests: Result<Vec<AccessRequest>, crate::error::AdminUiError>,
) -> Result<String, askama::Error> {
    match requests {
        Ok(requests) => {
            let rows = build_queue_rows(state, groups, &requests).await;
            QueuePartial {
                requests: rows,
                degraded: false,
                message: None,
            }
            .render()
        }
        Err(err) => QueuePartial {
            requests: vec![],
            degraded: true,
            message: Some(err.to_string()),
        }
        .render(),
    }
}

pub async fn queue_page(auth: RequireAuth, State(state): State<SharedState>) -> Response {
    if let Err(resp) = auth.require_dac_operator(&state.config.dac_operator_groups) {
        return resp;
    }
    let groups = dac_groups_for(&auth, &state);
    let queue_result = state.clients.ads_dac_queue(groups.as_deref()).await;
    let degraded = queue_result.is_err();
    let initial_html = match render_queue_partial(&state, groups.as_deref(), queue_result).await {
        Ok(html) => html,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let inner = QueuePageInner {
        degraded,
        initial_html,
    };

    match render_layout("DAC Queue", "dac", &auth.0, inner) {
        Ok(html) => Html(html).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

pub async fn queue_partial(auth: RequireAuth, State(state): State<SharedState>) -> Response {
    if let Err(resp) = auth.require_dac_operator(&state.config.dac_operator_groups) {
        return resp;
    }
    let groups = dac_groups_for(&auth, &state);
    match render_queue_partial(
        &state,
        groups.as_deref(),
        state.clients.ads_dac_queue(groups.as_deref()).await,
    )
    .await
    {
        Ok(html) => Html(html).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

async fn dac_action_response(
    result: crate::error::AdminResult<AccessRequest>,
    headers: &HeaderMap,
    state: &SharedState,
    groups: Option<&[String]>,
) -> Response {
    match result {
        Ok(request) => {
            info!(
                audit = true,
                event = "dac.action",
                request_id = %request.id,
                status = ?request.status,
                "dac action completed"
            );
            if is_htmx(headers) {
                let (datasets, projects) = lookup_maps(state, groups).await;
                // The precedent is counted from the queue, not from this one request: an
                // empty slice would quietly render as "first decision on this dataset".
                let queue = state
                    .clients
                    .ads_dac_queue(groups)
                    .await
                    .unwrap_or_default();
                return QueueRowTemplate {
                    row: build_queue_row(&request, &datasets, &projects, &queue),
                }
                .into_response();
            }
            axum::response::Redirect::to("/dac").into_response()
        }
        Err(err) => {
            tracing::warn!(error = %err, "dac action failed");
            if is_htmx(headers) {
                return (StatusCode::UNPROCESSABLE_ENTITY, err.to_string()).into_response();
            }
            (StatusCode::BAD_REQUEST, err.to_string()).into_response()
        }
    }
}

pub async fn approve(
    auth: RequireAuth,
    State(state): State<SharedState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Form(form): Form<DacActionForm>,
) -> Response {
    if let Err(resp) = auth.require_dac_operator(&state.config.dac_operator_groups) {
        return resp;
    }
    let groups = dac_groups_for(&auth, &state);
    let reason = form.reason.filter(|s| !s.trim().is_empty());
    dac_action_response(
        state
            .clients
            .ads_approve(id, reason, groups.as_deref())
            .await,
        &headers,
        &state,
        groups.as_deref(),
    )
    .await
}

pub async fn reject(
    auth: RequireAuth,
    State(state): State<SharedState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Form(form): Form<DacActionForm>,
) -> Response {
    if let Err(resp) = auth.require_dac_operator(&state.config.dac_operator_groups) {
        return resp;
    }
    let groups = dac_groups_for(&auth, &state);
    let reason = form.reason.filter(|s| !s.trim().is_empty());
    if reason.is_none() {
        return (StatusCode::BAD_REQUEST, "reason is required for reject").into_response();
    }
    dac_action_response(
        state
            .clients
            .ads_reject(id, reason, groups.as_deref())
            .await,
        &headers,
        &state,
        groups.as_deref(),
    )
    .await
}

pub async fn escalate(
    auth: RequireAuth,
    State(state): State<SharedState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Form(form): Form<DacActionForm>,
) -> Response {
    if let Err(resp) = auth.require_dac_operator(&state.config.dac_operator_groups) {
        return resp;
    }
    let groups = dac_groups_for(&auth, &state);
    let reason = form.reason.filter(|s| !s.trim().is_empty());
    if reason.is_none() {
        return (StatusCode::BAD_REQUEST, "reason is required for escalate").into_response();
    }
    dac_action_response(
        state
            .clients
            .ads_escalate(id, reason, groups.as_deref())
            .await,
        &headers,
        &state,
        groups.as_deref(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::QueuePartial;
    use crate::datetime::FormattedDateTime;
    use crate::entity::EntityRef;
    use askama::Template;

    fn sample_row() -> super::QueueRow {
        super::QueueRow {
            id: "req-1".into(),
            requester: "researcher@example.org".into(),
            dataset: EntityRef {
                id: "ds-1".into(),
                name: "Demo Cohort".into(),
                subtitle: Some("dataset-demo".into()),
                href: "/datasets/ds-1".into(),
            },
            project: EntityRef {
                id: "pr-1".into(),
                name: "Pilot Study".into(),
                subtitle: None,
                href: "/projects/pr-1".into(),
            },
            dac_group: "local-dac".into(),
            status: "Pending".into(),
            duo_summary: "Compatible — score 100/100".into(),
            duo_compatible: true,
            submitted: FormattedDateTime {
                display: "2026-06-17 18:55 UTC".into(),
                iso: "2026-06-17T18:55:00+00:00".into(),
            },
            resolved: false,
            precedent: "First decision on this dataset".into(),
            precedent_split: false,
            precedent_first: true,
        }
    }

    #[test]
    fn the_queue_names_missing_codes() {
        use ga4gh_types::{evaluate_duo_codes, DuoCode};
        let show = |dataset: &[DuoCode]| {
            super::duo_display(Some(&evaluate_duo_codes(dataset, &[DuoCode::Gru], 100)))
        };
        assert_eq!(
            show(&[DuoCode::Gru, DuoCode::Npu, DuoCode::Irb]),
            ("For the committee — missing: NPU, IRB".to_string(), false)
        );
        assert_eq!(
            show(&[DuoCode::Hmb]),
            ("Purpose not permitted — missing: HMB".to_string(), false)
        );
        assert_eq!(
            show(&[DuoCode::Gru]),
            ("Compatible — score 100/100".to_string(), true)
        );
    }

    #[test]
    fn degraded_queue_partial_renders_message() {
        let tpl = QueuePartial {
            requests: vec![],
            degraded: true,
            message: Some("ADS DAC queue returned 503".to_string()),
        };
        let html = tpl.render().expect("render degraded partial");
        assert!(html.contains("Service unavailable"));
        assert!(html.contains("503"));
    }

    #[test]
    fn queue_row_shows_dataset_name_not_bare_uuid() {
        let tpl = QueuePartial {
            requests: vec![sample_row()],
            degraded: false,
            message: None,
        };
        let html = tpl.render().expect("render queue");
        assert!(html.contains("Demo Cohort"));
        assert!(html.contains("Pilot Study"));
        assert!(html.contains("2026-06-17 18:55 UTC"));
    }

    /// The requirement is said beside the field, not in a dialog that stops the page.
    ///
    /// A browser alert blocks everything until it is dismissed, cannot be translated with
    /// the rest of the interface, and tells a reviewer at the most delicate moment that
    /// this corner of the product was not cared for. The server still enforces the rule
    /// (require_reason in the decision service); this is only where the person is told.
    #[test]
    fn no_action_opens_a_dialog_that_stops_the_page() {
        let template = include_str!("../../templates/dac/queue_row.html");
        for call in ["alert(", "confirm(", "prompt("] {
            assert!(
                !template.contains(call),
                "{call} is back in the queue row: it blocks the page and cannot be translated"
            );
        }
        assert!(
            template.contains("reason-note-"),
            "the requirement has to be said somewhere, and the field is where"
        );
        assert!(
            template.contains("role=\"status\""),
            "a message a sighted person sees must also be announced"
        );
    }

    /// A reason nobody wrote is not a reason.
    #[test]
    fn the_no_script_path_invents_no_reason() {
        let template = include_str!("../../templates/dac/queue_row.html");
        assert!(
            !template.contains("approved via form"),
            "the no-script form filled the reason in by itself, so the record carried a \
             sentence no reviewer wrote; approve needs no reason, so it now sends none"
        );
    }

    #[test]
    fn an_open_row_says_what_was_decided_here_before() {
        let mut row = sample_row();
        row.precedent = "2 earlier requests here were approved".into();
        row.precedent_first = false;
        let html = QueuePartial {
            requests: vec![row],
            degraded: false,
            message: None,
        }
        .render()
        .expect("render queue");
        assert!(html.contains("2 earlier requests here were approved"));
        assert!(!html.contains("dac-precedent-split"));
    }

    #[test]
    fn a_split_precedent_is_marked_so_a_reviewer_cannot_miss_it() {
        let mut row = sample_row();
        row.precedent = "Earlier decisions here disagree: 2 approved, 1 rejected".into();
        row.precedent_split = true;
        row.precedent_first = false;
        let html = QueuePartial {
            requests: vec![row],
            degraded: false,
            message: None,
        }
        .render()
        .expect("render queue");
        assert!(html.contains("dac-precedent-split"));
        assert!(html.contains("disagree"));
        assert!(html.contains("went both ways"));
    }

    #[test]
    fn a_resolved_row_carries_no_precedent_block() {
        let mut row = sample_row();
        row.resolved = true;
        row.precedent = "2 earlier requests here were approved".into();
        row.precedent_first = false;
        let html = QueuePartial {
            requests: vec![row],
            degraded: false,
            message: None,
        }
        .render()
        .expect("render queue");
        assert!(!html.contains("dac-precedent"));
        assert!(html.contains("no further action"));
    }

    #[test]
    fn resolved_queue_row_shows_status_without_actions() {
        let mut row = sample_row();
        row.status = "Approved".into();
        row.resolved = true;
        let tpl = QueuePartial {
            requests: vec![row],
            degraded: false,
            message: None,
        };
        let html = tpl.render().expect("render resolved row");
        assert!(html.contains("Approved"));
        assert!(html.contains("no further action"));
        assert!(html.contains("queue-row-resolved"));
        assert!(!html.contains("btn-primary"));
    }

    #[test]
    fn empty_queue_shows_clear_message() {
        let tpl = QueuePartial {
            requests: vec![],
            degraded: false,
            message: None,
        };
        let html = tpl.render().expect("render empty queue");
        assert!(html.contains("Queue is clear"));
    }
}
