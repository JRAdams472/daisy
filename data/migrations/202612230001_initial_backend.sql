CREATE TABLE users (
    id BIGSERIAL PRIMARY KEY,
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    email TEXT,
    display_name TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (issuer, subject)
);

CREATE TABLE patterns (
    id BIGSERIAL PRIMARY KEY,
    author_user_id BIGINT NOT NULL REFERENCES users (id),
    owner_user_id BIGINT REFERENCES users (id),
    status TEXT NOT NULL CHECK (status IN ('private', 'pending', 'approved')),
    name TEXT NOT NULL,
    definition JSONB NOT NULL,
    reject_reason TEXT CHECK (reject_reason IS NULL OR char_length(reject_reason) <= 1000),
    submitted_at TIMESTAMPTZ,
    reviewed_at TIMESTAMPTZ,
    reviewed_by_user_id BIGINT REFERENCES users (id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((status = 'approved') = (owner_user_id IS NULL)),
    CHECK ((status = 'pending') = (submitted_at IS NOT NULL))
);

CREATE INDEX patterns_owner_idx ON patterns (owner_user_id, id);
CREATE INDEX patterns_status_submitted_idx ON patterns (status, submitted_at);

CREATE TABLE pattern_edit_proposals (
    id BIGSERIAL PRIMARY KEY,
    pattern_id BIGINT NOT NULL REFERENCES patterns (id),
    proposer_user_id BIGINT NOT NULL REFERENCES users (id),
    definition JSONB NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'rejected')),
    reject_reason TEXT CHECK (reject_reason IS NULL OR char_length(reject_reason) <= 1000),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    reviewed_at TIMESTAMPTZ,
    reviewed_by_user_id BIGINT REFERENCES users (id)
);

CREATE INDEX pattern_edit_proposals_status_idx ON pattern_edit_proposals (status, created_at);
CREATE INDEX pattern_edit_proposals_pattern_idx ON pattern_edit_proposals (pattern_id, id);
