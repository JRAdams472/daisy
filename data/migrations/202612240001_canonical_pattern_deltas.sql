CREATE TABLE pattern_deltas (
    id BIGSERIAL PRIMARY KEY,
    pattern_id BIGINT NOT NULL REFERENCES patterns (id) ON DELETE CASCADE,
    user_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    point_deltas JSONB NOT NULL,
    base_updated_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (pattern_id, user_id),
    CHECK (jsonb_typeof(point_deltas) = 'object')
);

CREATE INDEX pattern_deltas_user_idx ON pattern_deltas (user_id, pattern_id);
CREATE INDEX pattern_deltas_pattern_idx ON pattern_deltas (pattern_id, user_id);
