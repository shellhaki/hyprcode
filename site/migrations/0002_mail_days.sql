-- How many hello emails went out each day. It holds no addresses.
CREATE TABLE mail_days (
  day TEXT PRIMARY KEY NOT NULL,
  sent INTEGER NOT NULL
) WITHOUT ROWID;
