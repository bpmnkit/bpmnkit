-- SHA-256 of what this build's single-use upload stored. A build succeeds only with that artifact,
-- so a builder cannot claim another build's object that already sits in R2.
ALTER TABLE builds ADD COLUMN uploaded_artifact TEXT;
