# ADS event model

ADS emits audit events to the `audit_events` SQL table and structured logs. `GET /audit/events` returns those rows. This is not a hash chain.

## Event types

| Event | Type string | When emitted |
|-------|-------------|--------------|
| Grant created | `grant.created` | DAC approval, DUO auto-approval, or institutional grant insert |
| Grant revoked | `grant.revoked` | `DELETE /grants/{id}` |
| Request created | `request.created` | `POST /access-requests` |
| Request approved | `request.approved` | DAC approve or DUO auto-approval |
| Request rejected | `request.rejected` | DAC reject |
| Request escalated | `request.escalated` | DAC escalate |

## Payload shape

Each event is an `AdsEvent`:

```json
{
  "id": "uuid",
  "event_type": "grant.created",
  "occurred_at": "2026-06-12T12:00:00Z",
  "payload": {
    "grant_id": "uuid",
    "researcher_id": "researcher@example.org",
    "dataset_id": "uuid"
  }
}
```

Payload keys vary by event type:

- **grant.created** — `grant_id`, `researcher_id`, `dataset_id`
- **grant.revoked** — `grant_id`, `researcher_id`, `dataset_id`, `actor` (when known)
- **request.created** — `request_id`, `researcher_id`, `dataset_id`, `project_id`
- **request.approved** / **request.rejected** / **request.escalated** — `request_id`, `researcher_id`, `dataset_id`, `project_id`, `actor`

## HTTP export

Events are queryable via ADS:

```http
GET /ads/v1/audit/events?limit=50&offset=0
X-API-Key: {dac-or-admin-key}
```

Optional filters: `event_type`, `since`, `until`, `entity_id` (matches any payload UUID field).

The **admin-ui** dashboard activity feed and audit log page consume this endpoint server-side and resolve dataset/project names for display.

## Access decisions vs events

**AccessDecision** records (table `access_decisions`) capture DAC/system outcomes with actor
and reason — suitable for DACReS-style audit. **AdsEvent** records are lighter-weight
integration hooks for downstream SIEM, webhooks, or analytics.

The two must stay in step for every outcome. Escalation recorded a decision but emitted no
event for a while, so the admin UI's audit view and its CSV export — both of which read
events, not decisions — showed nothing for the step where a decision changed hands, and a
downstream SIEM saw approvals and rejections but never an escalation. Any new outcome needs
both halves: a decision row and an event, with a stored name in `event_type_str` and
`parse_event_type`.

## Future extensions

- Webhook delivery on event insert
- CloudEvents envelope
- Correlation ids linking broker login, access request, and grant
