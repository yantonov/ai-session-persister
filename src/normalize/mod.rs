/// One transcript in the shape of the database schema.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Session {
    pub external_id: String,
    pub cwd: Option<String>,
    pub parent_external_id: Option<String>,
    pub title: Option<String>,
    pub model: Option<String>,
    pub started_at: Option<String>,
    pub updated_at: Option<String>,
    /// Every complete transcript line, unmodified. Line numbers start at 1.
    pub records: Vec<String>,
    pub events: Vec<Event>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Event {
    pub line_no: usize,
    pub block_no: usize,
    pub kind: Kind,
    pub timestamp: Option<String>,
    pub role: Option<String>,
    pub text: Option<String>,
    pub model: Option<String>,
    pub usage_json: Option<String>,
    pub native_id: Option<String>,
    pub native_parent_id: Option<String>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub is_error: Option<bool>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Message,
    ToolCall,
    ToolResult,
    Checkpoint,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Message => "message",
            Kind::ToolCall => "tool_call",
            Kind::ToolResult => "tool_result",
            Kind::Checkpoint => "checkpoint",
        }
    }
}
