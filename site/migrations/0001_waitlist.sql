-- One column on purpose: we store the email address and nothing else.
CREATE TABLE waitlist (
  email TEXT PRIMARY KEY NOT NULL
) WITHOUT ROWID;
