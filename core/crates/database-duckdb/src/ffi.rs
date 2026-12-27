//! The few calls of DuckDB's C interface the driver makes, written by hand
//! from the pinned release's `duckdb.h` (v2.0.1): the same ones Swift's
//! `DuckDBDriver` makes through `CDuckDB.h`. The materialised result's calls
//! (`duckdb_value_varchar`…) are deprecated in the header, not gone from the
//! library: every value is read as text through them.
//!
//! A handle is a pointer to a struct DuckDB owns, opaque here.

use std::ffi::{c_char, c_int, c_void};

pub type Idx = u64;
/// `duckdb_state`: `DuckDBSuccess` is 0.
pub type State = c_int;
pub const SUCCESS: State = 0;
/// `duckdb_statement_type`.
pub type StatementType = c_int;
pub const STATEMENT_SELECT: StatementType = 1;
pub const STATEMENT_INSERT: StatementType = 2;
pub const STATEMENT_UPDATE: StatementType = 3;
pub const STATEMENT_DELETE: StatementType = 5;
pub const STATEMENT_MERGE_INTO: StatementType = 30;
/// `duckdb_type`.
pub type TypeId = c_int;
pub const TYPE_DECIMAL: TypeId = 19;

#[repr(C)]
pub struct Opaque {
    _internal: *mut c_void,
}
pub type Database = *mut Opaque;
pub type Connection = *mut Opaque;
pub type Config = *mut Opaque;
pub type InstanceCache = *mut Opaque;
pub type Prepared = *mut Opaque;
pub type LogicalType = *mut Opaque;

/// `duckdb_result`, field for field: the caller owns its memory, DuckDB
/// fills it and `duckdb_destroy_result` empties it.
#[repr(C)]
pub struct QueryResult {
    deprecated_column_count: Idx,
    deprecated_row_count: Idx,
    deprecated_rows_changed: Idx,
    deprecated_columns: *mut c_void,
    deprecated_error_message: *mut c_char,
    internal_data: *mut c_void,
}

impl QueryResult {
    /// An empty one to be filled: what `duckdb_result result;` holds in C
    /// before a query, zeroed so destroying it unfilled is harmless.
    pub fn empty() -> QueryResult {
        QueryResult {
            deprecated_column_count: 0,
            deprecated_row_count: 0,
            deprecated_rows_changed: 0,
            deprecated_columns: std::ptr::null_mut(),
            deprecated_error_message: std::ptr::null_mut(),
            internal_data: std::ptr::null_mut(),
        }
    }
}

// SAFETY (of the block): each declaration is the header's own signature.
unsafe extern "C" {
    pub fn duckdb_library_version() -> *const c_char;
    pub fn duckdb_free(ptr: *mut c_void);

    pub fn duckdb_create_config(out: *mut Config) -> State;
    pub fn duckdb_set_config(config: Config, name: *const c_char, option: *const c_char) -> State;
    pub fn duckdb_destroy_config(config: *mut Config);

    pub fn duckdb_create_instance_cache() -> InstanceCache;
    pub fn duckdb_get_or_create_from_cache(
        cache: InstanceCache,
        path: *const c_char,
        out: *mut Database,
        config: Config,
        error: *mut *mut c_char,
    ) -> State;
    pub fn duckdb_open_ext(
        path: *const c_char,
        out: *mut Database,
        config: Config,
        error: *mut *mut c_char,
    ) -> State;
    pub fn duckdb_close(database: *mut Database);
    pub fn duckdb_connect(database: Database, out: *mut Connection) -> State;
    pub fn duckdb_disconnect(connection: *mut Connection);
    pub fn duckdb_interrupt(connection: Connection);

    pub fn duckdb_prepare(
        connection: Connection,
        query: *const c_char,
        out: *mut Prepared,
    ) -> State;
    pub fn duckdb_destroy_prepare(prepared: *mut Prepared);
    pub fn duckdb_prepared_statement_type(prepared: Prepared) -> StatementType;
    pub fn duckdb_prepared_statement_column_count(prepared: Prepared) -> Idx;
    pub fn duckdb_prepared_statement_column_name(prepared: Prepared, column: Idx) -> *const c_char;
    pub fn duckdb_prepared_statement_column_logical_type(
        prepared: Prepared,
        column: Idx,
    ) -> LogicalType;
    pub fn duckdb_execute_prepared(prepared: Prepared, out: *mut QueryResult) -> State;

    pub fn duckdb_query(
        connection: Connection,
        query: *const c_char,
        out: *mut QueryResult,
    ) -> State;
    pub fn duckdb_destroy_result(result: *mut QueryResult);
    pub fn duckdb_result_error(result: *mut QueryResult) -> *const c_char;
    pub fn duckdb_result_statement_type(result: QueryResult) -> StatementType;
    pub fn duckdb_column_count(result: *mut QueryResult) -> Idx;
    pub fn duckdb_column_name(result: *mut QueryResult, column: Idx) -> *const c_char;
    pub fn duckdb_column_logical_type(result: *mut QueryResult, column: Idx) -> LogicalType;
    pub fn duckdb_row_count(result: *mut QueryResult) -> Idx;
    pub fn duckdb_rows_changed(result: *mut QueryResult) -> Idx;
    pub fn duckdb_value_is_null(result: *mut QueryResult, column: Idx, row: Idx) -> bool;
    pub fn duckdb_value_varchar(result: *mut QueryResult, column: Idx, row: Idx) -> *mut c_char;

    pub fn duckdb_logical_type_get_alias(logical: LogicalType) -> *mut c_char;
    pub fn duckdb_get_type_id(logical: LogicalType) -> TypeId;
    pub fn duckdb_decimal_width(logical: LogicalType) -> u8;
    pub fn duckdb_decimal_scale(logical: LogicalType) -> u8;
    pub fn duckdb_destroy_logical_type(logical: *mut LogicalType);
}
