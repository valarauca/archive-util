use rusqlite::{
    types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql},
    Transaction,
    Statement,
};


#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct PathPK(i64);
impl FromSql for PathPK {
    fn column_result(value: ValueRef<'_>) -> Result<Self, FromSqlError> {
        value.as_i64().map(PathPK)
    }
}
impl ToSql for PathPK {
    fn to_sql(&self) -> Result<ToSqlOutput<'_>, rusqlite::Error> {
        Ok(ToSqlOutput::from(self.0))
    }
}

/// Wraps a prepared statement to upsert a path
pub struct UpsertPath<'a>(Statement<'a>);
impl<'a> UpsertPath<'a> {

    pub fn new(tx: &'a Transaction) -> rusqlite::Result<UpsertPath<'a>> {
        let statement = tx.prepare("insert into path(path) values (?1) on conflict(path) do update set path = path returning id")?;
        Ok(Self(statement))
    }

    pub fn exec(&mut self, path: &str) -> rusqlite::Result<PathPK> {
        self.0.clear_bindings();
        self.0.query_one((path,), |row| row.get::<_,PathPK>(0))
    }
}

/// Remove paths which do not map to an inode
pub fn clean_paths(t: &Transaction) -> rusqlite::Result<usize> {
    t.execute("delete from path where path_id not in (select path_id from path_inode_relationship )", ())
}
