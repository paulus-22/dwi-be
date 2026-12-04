-- Event section configuration: which invitation sections show, in what order.
-- Additive — an event with no rows renders the full default section set.
CREATE TABLE IF NOT EXISTS event_section (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    event_id     UUID NOT NULL REFERENCES "event"("id") ON DELETE CASCADE,
    section_key  TEXT NOT NULL,
    sort_order   INTEGER NOT NULL DEFAULT 0,
    enabled      BOOLEAN NOT NULL DEFAULT true,
    -- Per-section style/config overrides (used by later phases).
    config       JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (event_id, section_key)
);
CREATE INDEX IF NOT EXISTS event_section_event_idx ON event_section (event_id, sort_order);
