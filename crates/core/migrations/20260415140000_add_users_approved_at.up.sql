ALTER TABLE users ADD COLUMN approved_at TIMESTAMPTZ NULL;

UPDATE users SET approved_at = NOW() WHERE is_admin = TRUE;
