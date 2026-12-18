//! Persistence defaults and domain constants used by repository consumers.

pub use attricat_domain::constants::*;

/// Password sign-in attempts per account in a rate-limit window from
/// browsers that have not signed in to it before, and separately per account
/// and browser from each one that has. Wrong current passwords in a password
/// change have a budget of their own per account. A successful sign-in starts
/// the count again.
pub const LOGIN_ATTEMPTS_PER_WINDOW: i32 = 20;
/// Failed password sign-ins per client address in a rate-limit window, across
/// accounts, from browsers no account has signed in from. An office can share
/// one address, so a sign-in that succeeds does not count.
pub const CLIENT_LOGIN_FAILURES_PER_WINDOW: i32 = 100;
/// Wrong two-step login codes per account in a rate-limit window, however
/// many sign-ins they are spread over.
pub const TWO_STEP_FAILURES_PER_WINDOW: i32 = 10;
/// Wrong codes one sign-in may try before the password must be entered again.
pub const TWO_STEP_FAILURES_PER_SIGN_IN: i32 = 5;
/// Browsers remembered per account; signing in on another forgets the oldest.
pub const MAX_SIGN_IN_DEVICES_PER_ACCOUNT: i64 = 20;
/// Global request connections, shared by every workspace.
pub const REQUEST_POOL_CONNECTIONS: u32 = 10;
/// Global task/worker connections, shared by every workspace.
pub const TASK_POOL_CONNECTIONS: u32 = 10;
/// Global event-dispatcher connections, shared by every workspace: enough
/// for the default workspace concurrency of the two built-in handlers.
pub const DISPATCHER_POOL_CONNECTIONS: u32 = 8;
