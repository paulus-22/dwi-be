-- Custom themes now carry a layout template: the section config
-- (which invitation sections show, in what order) that applies when the
-- theme is assigned. Additive; existing themes get an empty template.
ALTER TABLE "custom_theme" ADD COLUMN IF NOT EXISTS "sections" JSONB NOT NULL DEFAULT '[]'::jsonb;
