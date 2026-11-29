-- Per-event PIN that unlocks the public "Cherish the Moment" attendance
-- gallery (/cherish/{slug}). NULL = not enabled. The PIN is never exposed
-- through the public event payload; only via the protected unlock/read.
ALTER TABLE "event" ADD COLUMN IF NOT EXISTS "cherishPin" text;
