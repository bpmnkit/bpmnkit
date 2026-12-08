-- At most one deployment per (env, process) is being created. `hasCreating` checks first, but two
-- concurrent deploys can both pass that check; this index makes the second insert fail instead of
-- allocating a second partition and Fly app.
CREATE UNIQUE INDEX deployments_one_creating ON deployments (env, process_id) WHERE status = 'creating';
