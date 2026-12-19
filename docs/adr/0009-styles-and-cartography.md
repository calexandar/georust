# ADR 0009: Reusable styles and cartography

- **Status:** Accepted
- **Date:** 2026-12-19
- **Deciders:** GeoRust project

## Context

Phase 6 rendered every public layer with one built-in style. That made WMS
usable, but it left the appearance of maps outside the control plane and made
the layer `default_style` key a loose identifier with no defined behavior.
Phase 7 needs one canonical style representation that the editor, style
registry, SLD conversion, and renderer all share. It also needs reusable styles,
layer association, previews before publication, and scale- and attribute-aware
rules without introducing a native cartography dependency.

Unsupported style properties are a correctness problem, not just a usability
problem. If a client sends a dash pattern or a label expression that the
renderer does not understand, silently dropping it produces a map that does not
match the author's intent. The style format therefore has to reject unknown
properties and invalid values explicitly.

## Decision

**One canonical style schema.** `georust-render::style` defines
`StyleDefinition { rules }`. Every struct uses `#[serde(deny_unknown_fields)]`,
so an unsupported property fails during deserialization. The style registry,
web editor, management API, SLD importer, and renderer all use this type rather
than translating between parallel representations.

**Symbolizers and properties.** A style rule may contain:

- point symbolizers with size, circle/square/triangle shape, optional fill, and
  optional stroke;
- line symbolizers with stroke color, opacity, and width;
- polygon symbolizers with optional fill and optional stroke;
- text symbolizers with a property or literal label, size, fill, and optional
  halo.

Colors are canonical `#RRGGBB` strings. Opacity is in `0..=1`. Sizes, stroke
widths, and halo widths are bounded, and a point or polygon must have at least
one of fill or stroke. These semantic constraints are checked by
`StyleDefinition::validate` after serde has rejected unknown fields.

**Rules.** A rule has an optional name, optional minimum and maximum scale
denominators, an AND-only list of attribute filters, and one or more
symbolizers. A rule is active when the map scale denominator falls inside its
range. Filters support equality, inequality, and ordered comparisons over
boolean, numeric, or string values. A missing attribute never matches. Limits
bound rules per style, filters and symbolizers per rule, and label length.

**Registry and versioning.** The `styles` table stores the current definition,
a UUIDv7 `public_id`, an organization-owned normalized name, metadata, and the
current version. `style_versions` stores an append-only snapshot for every
create and every real update. Updates that do not change the definition or
metadata do not create a version. Create, update, rename, and delete are
audited. A rename rewrites layer defaults that referenced the old name, and a
delete clears defaults before removing the style.

**Layer association and defaults.** `layer_style` is a many-to-many join
between layers and styles. A layer may reference multiple styles, and its
`default_style` must be one of those associated style names when set through the
association endpoint. WMS `STYLES=default` (or an empty style) resolves to the
layer default, falling back to the built-in style when no default is configured.
An explicit style name must match an associated style; otherwise the request
fails with `StyleNotDefined`. The existing loose layer configuration field is
kept for compatibility with pre-Phase-7 data.

**Preview before publication.** The web and management APIs expose preview
endpoints that accept a draft definition and return PNG without saving it. The
preview uses the selected organization layer when one is supplied, or a small
deterministic sample scene otherwise. The saved style itself is unchanged by a
preview request.

**SLD subset.** `georust-render::sld` imports and exports a practical SLD 1.0
subset: one user or named layer and style, one feature-type style, rules with
scale denominators, AND-only property filters, point marks, line and polygon
symbolizers, and text labels. XML is parsed with `xmlparser`, without DTD
support. `Or`, `Not`, dash arrays, vendor options, external graphics, and other
unsupported constructs are rejected with an explicit error instead of being
ignored. Export emits standard `UserLayer`/`UserStyle`/`CssParameter` documents
that round-trip through the importer.

**WMS output.** Capabilities advertise the built-in default style plus each
style associated with a layer. `GetMap` resolves the requested style per layer,
passes feature attributes to the renderer for filters and labels, and computes a
scale denominator from the request extent and image width. The built-in style
still reproduces the Phase 6 appearance for layers without a configured style.

**Scopes and authorization.** Styles are organization-scoped. Members may view
styles; admins may create, update, delete, import, and change layer
associations. The management API adds `styles:read` and `styles:write` token
scopes and enforces the same organization and role checks as the dashboard.

## Consequences

- Style authors get one validated format and immediate feedback for unsupported
  properties instead of maps that silently differ from the intended design.
- Styles are reusable across layers and versioned independently of layer
  configuration. A style update is visible to every layer that references it.
- The registry stores JSONB snapshots, so style history is inspectable without a
  separate rendering service.
- SLD support is deliberately narrower than full OGC SLD. Unsupported documents
  fail with a clear message rather than importing a partial style.
- The renderer remains pure Rust and the control plane keeps the HTTP, database,
  and authorization boundaries.
- Label placement is deterministic but simple: labels are drawn at geometry
  anchors without collision avoidance or line following. Advanced cartography
  remains future work.

## Verification

- `georust-render` tests cover each symbolizer, rule scale ranges, attribute
  filters, labels and halos, unknown-property rejection, and SLD import/export
  round trips.
- Style feature tests cover validation, versioning, audit records, organization
  and role scoping, API token scopes, layer association/default validation,
  draft previews, and SLD import/export.
- WMS tests cover associated-style selection, capabilities style advertising,
  default-style resolution, and unknown-style exceptions.
- `cargo fmt --all`, clippy with warnings denied, the workspace test suite with a
  PostGIS database, `npm run types:check`, and `npm run check` are the required
  final checks.
