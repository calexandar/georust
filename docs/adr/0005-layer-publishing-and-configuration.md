# ADR 0005: Layer publishing and configuration

- **Status:** Accepted
- **Date:** 2026-12-14
- **Deciders:** GeoRust project

## Context

Phase 3 turns discovered datasets into stable, permission-aware published
layers. A layer must describe its source, metadata, coordinate reference
systems, exposed attributes, query limits, style assignment, and publication
state without becoming a second copy of the data. Changes need to be validated,
auditable, and reversible, and public services need one reliable rule for
deciding whether a layer may be served.

## Decision

1. **A layer references its dataset.** `layers.dataset_id` is the only link to
   source data. Layer configuration is stored inline on the layer; feature data
   stays in the source dataset and is never copied into control-plane tables.
2. **Externally visible layers use a non-guessable identifier.** Each layer gets
   a time-ordered UUIDv7 `public_id`, which is the route key for the dashboard
   and management API. Internal keys remain ordinary database ids.
3. **Configuration is versioned as append-only snapshots.** `layer_versions`
   stores a full `LayerConfiguration` snapshot for every create and for every
   update that actually changes configuration. Version 1 is written when the
   layer is created. Enabling, disabling, publishing, and unpublishing change
   state rather than configuration, so they are recorded in the audit log
   without creating a new configuration version.
4. **The source dataset constrains the configuration.** The dataset must be a
   vector dataset in the same organization. The layer records the dataset's
   native SRID separately from a list of supported output SRIDs. Exposed
   attributes must exist on the dataset; an empty selection exposes all
   attributes. Names are normalized to safe collection identifiers, and layer
   names are unique per organization.
5. **Publication is a single gate.** A layer is public only when it is both
   enabled and published (`Layer::is_public`). `layers::public_by_public_id`
   applies the same filter, so a disabled or unpublished layer is treated as
   missing by future data-plane services. Management authorization still checks
   organization membership and roles independently.
6. **Styles are referenced, not embedded.** `default_style` stores the name of a
   reusable style. Phase 3 kept the key intentionally loose; Phase 7 adds the
   style registry, the `layer_style` association, and validation that a default
   selected through the association endpoint belongs to the layer. WMS resolves
   the default against associated styles and falls back to the built-in style.
7. **The management API mirrors the dashboard.** Layer endpoints use dedicated
   `layers:read` and `layers:write` token scopes and enforce the same
   organization ownership, validation, versioning, and audit behavior as the
   web handlers.

## Consequences

- Layer configuration can be inspected and replayed from immutable snapshots,
  while the source dataset remains the single copy of feature data.
- A dataset resync can change its native CRS or attributes; the next layer
  update records those source-derived values in a new version.
- A published layer can be disabled immediately without losing its publication
  timestamp, and re-enabling it restores public access until explicitly
  unpublished.
- Public collection identifiers are stable and non-enumerable, but the
  human-readable layer name must remain unique within an organization.
- The style key remains a layer-level default, while the Phase 7 registry owns
  the reusable definitions and the many-to-many layer association. Layers
  without a configured default continue to render with the built-in style.
