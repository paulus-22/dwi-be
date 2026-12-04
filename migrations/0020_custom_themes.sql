-- Custom themes: dashboard-designed palettes/designs reusable across events.
-- Additive — existing events keep their base theme + themeTokens untouched.
CREATE TABLE IF NOT EXISTS custom_theme (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name            TEXT NOT NULL,
    -- { type, ornament, cover, shape, events, note } — the invitation design.
    design          JSONB NOT NULL DEFAULT '{}'::jsonb,
    -- Invitation palette {tokenKey: hex} (same key set as the built-in themes).
    tokens          JSONB NOT NULL DEFAULT '{}'::jsonb,
    -- Scanner palette {token: hex} (the scanner's --color-* token names).
    scanner_tokens  JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_by      UUID REFERENCES "admin_user"("id") ON DELETE SET NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Optional reference from an event to a custom theme. The event keeps its
-- base named theme as fallback; deleting the theme falls back (SET NULL).
ALTER TABLE "event" ADD COLUMN IF NOT EXISTS "customThemeId" UUID REFERENCES custom_theme(id) ON DELETE SET NULL;
