use bear_query::{BearDb, NoteId, NotesQuery, SearchQuery, SortOn};
use rmcp::{
  ErrorData as McpError,
  handler::server::{ServerHandler, router::tool::ToolRouter, wrapper::Parameters},
  model::{
    CallToolResult, Content, ErrorCode, Implementation, ProtocolVersion, ServerCapabilities,
    ServerInfo,
  },
  tool, tool_handler, tool_router,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Debug, Clone)]
pub struct BearService {
  tool_router: ToolRouter<Self>,
}

impl BearService {
  fn get_db(&self) -> Result<BearDb, McpError> {
    BearDb::new().map_err(|e| McpError {
      code: ErrorCode(-32603),
      message: Cow::from(format!("Failed to initialize Bear database: {}", e)),
      data: None,
    })
  }
}

// Request/Response types for tools
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchNotesRequest {
  #[schemars(description = "Search query to match against note titles and content")]
  pub query: Option<String>,
  #[schemars(description = "Only return pinned notes")]
  pub pinned_only: Option<bool>,
  #[schemars(description = "Include trashed notes in results")]
  pub include_trashed: Option<bool>,
  #[schemars(description = "Include archived notes in results")]
  pub include_archived: Option<bool>,
  #[schemars(description = "Maximum number of results to return (default: no limit)")]
  pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GetNoteRequest {
  #[schemars(description = "The unique identifier of the note to retrieve")]
  pub note_id: String,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct NoteInfo {
  pub id: String,
  pub title: String,
  pub preview: String,
  pub modified: String,
  pub created: String,
  pub is_pinned: bool,
}

#[tool_router]
impl BearService {
  pub fn new() -> Self {
    Self {
      tool_router: Self::tool_router(),
    }
  }

  #[tool(
    description = "Search for notes in Bear by title or content. Can filter by pinned, trashed, or archived status."
  )]
  async fn search_notes(
    &self,
    Parameters(request): Parameters<SearchNotesRequest>,
  ) -> Result<CallToolResult, McpError> {
    tracing::debug!("Searching notes with query: {:?}", request.query);

    let db = self.get_db()?;

    let notes = if let Some(query_text) = request.query {
      // Use the new SearchQuery API for text search
      let mut search_query = SearchQuery::new(query_text).sort_by(SortOn::Modified.desc());

      if let Some(limit) = request.limit {
        search_query = search_query.limit(limit);
      } else {
        search_query = search_query.no_limit();
      }

      if request.include_trashed.unwrap_or(false) {
        search_query = search_query.include_trashed();
      }

      if request.include_archived.unwrap_or(false) {
        search_query = search_query.include_archived();
      }

      db.search(search_query).map_err(|e| McpError {
        code: ErrorCode(-32603),
        message: Cow::from(format!("Failed to search notes: {}", e)),
        data: None,
      })?
    } else {
      // No search query provided - use NotesQuery to get all notes
      let mut query = NotesQuery::new();

      if let Some(limit) = request.limit {
        query = query.limit(limit);
      } else {
        query = query.no_limit();
      }

      if request.include_trashed.unwrap_or(false) {
        query = query.include_trashed();
      }

      if request.include_archived.unwrap_or(false) {
        query = query.include_archived();
      }

      db.notes(query).map_err(|e| McpError {
        code: ErrorCode(-32603),
        message: Cow::from(format!("Failed to query notes: {}", e)),
        data: None,
      })?
    };

    // Filter by pinned status if requested
    let filtered_notes: Vec<_> = if let Some(pinned_only) = request.pinned_only {
      if pinned_only {
        notes.into_iter().filter(|note| note.is_pinned()).collect()
      } else {
        notes
      }
    } else {
      notes
    };

    // Format results
    let results: Vec<NoteInfo> = filtered_notes
      .iter()
      .map(|note| {
        let content = note.content().unwrap_or("");
        let preview = if content.len() > 200 {
          format!("{}...", &content[..200])
        } else {
          content.to_string()
        };

        NoteInfo {
          id: note.id().as_str().to_string(),
          title: note.title().to_string(),
          preview,
          modified: note.modified().to_string(),
          created: note.created().to_string(),
          is_pinned: note.is_pinned(),
        }
      })
      .collect();

    let result_text = serde_json::to_string_pretty(&results).map_err(|e| McpError {
      code: ErrorCode(-32603),
      message: Cow::from(format!("Failed to serialize results: {}", e)),
      data: None,
    })?;

    Ok(CallToolResult::success(vec![Content::text(result_text)]))
  }

  #[tool(description = "Get the full content of a specific note by its unique ID.")]
  async fn get_note(
    &self,
    Parameters(request): Parameters<GetNoteRequest>,
  ) -> Result<CallToolResult, McpError> {
    tracing::debug!("Getting note with ID: {}", request.note_id);

    let db = self.get_db()?;

    // Use the direct note lookup API
    let note_id = NoteId::new(request.note_id.clone());

    let note = db
      .note(&note_id)
      .map_err(|e| McpError {
        code: ErrorCode(-32603),
        message: Cow::from(format!("Failed to get note: {}", e)),
        data: None,
      })?
      .ok_or_else(|| McpError {
        code: ErrorCode(-32602),
        message: Cow::from(format!("Note with ID {} not found", request.note_id)),
        data: None,
      })?;

    let note_data = serde_json::json!({
      "id": note.id().as_str(),
      "title": note.title(),
      "content": note.content().unwrap_or(""),
      "modified": note.modified().to_string(),
      "created": note.created().to_string(),
      "is_pinned": note.is_pinned(),
    });

    let result_text = serde_json::to_string_pretty(&note_data).map_err(|e| McpError {
      code: ErrorCode(-32603),
      message: Cow::from(format!("Failed to serialize note: {}", e)),
      data: None,
    })?;

    Ok(CallToolResult::success(vec![Content::text(result_text)]))
  }

  #[tool(description = "List all tags in the Bear database.")]
  async fn list_tags(&self) -> Result<CallToolResult, McpError> {
    tracing::debug!("Listing all tags");

    let db = self.get_db()?;

    let tags = db.tags().map_err(|e| McpError {
      code: ErrorCode(-32603),
      message: Cow::from(format!("Failed to query tags: {}", e)),
      data: None,
    })?;

    let tag_list: Vec<_> = tags
      .iter()
      .map(|tag| {
        let modified_str = tag
          .modified()
          .map(|dt| dt.to_string())
          .unwrap_or_else(|| "unknown".to_string());

        serde_json::json!({
          "name": tag.name(),
          "modified": modified_str,
        })
      })
      .collect();

    let result_text = serde_json::to_string_pretty(&tag_list).map_err(|e| McpError {
      code: ErrorCode(-32603),
      message: Cow::from(format!("Failed to serialize tags: {}", e)),
      data: None,
    })?;

    Ok(CallToolResult::success(vec![Content::text(result_text)]))
  }
}

#[tool_handler]
impl ServerHandler for BearService {
  fn get_info(&self) -> ServerInfo {
    ServerInfo {
      protocol_version: ProtocolVersion::V_2024_11_05,
      capabilities: ServerCapabilities::builder().enable_tools().build(),
      server_info: Implementation::from_build_env(),
      instructions: Some(
        "A read-only MCP server for querying Bear notes. You can search notes, \
        retrieve specific notes by ID, and list all tags. All operations are \
        read-only and safe."
          .to_string(),
      ),
    }
  }
}
