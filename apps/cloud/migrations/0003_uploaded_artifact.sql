-- SHA-256 of what this build's single-use upload stored. A build succeeds only with that artifact,
-- so a builder cannot claim another build's object that already sits in R2.
ALTER TABLE builds ADD COLUMN uploaded_artifact TEXT;

-- Hash of the source with XML comments removed: comments cannot change behaviour, so an equal
-- model hash is what lets a redeploy swap the binary in place (routes/deployments.ts).
ALTER TABLE builds ADD COLUMN model_hash TEXT;
