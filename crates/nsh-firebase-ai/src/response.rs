use nsh_firebase_core::{
    logging::{LogLevel, log},
    wire_gen::codes::ai as codes,
};
use serde::{Deserialize, Serialize};

use crate::{
    content::{Content, FunctionCall, GenerativeContentBlob, Part},
    enums::{
        BlockReason, FinishReason, HarmCategory, HarmProbability, HarmSeverity, Modality, Role,
        UrlRetrievalStatus,
    },
    error::{AIError, CustomErrorData},
};

record! {
    ModalityTokenCount {
        modality: Modality,
        token_count: u64,
    }
    UsageMetadata {
        prompt_token_count: u64,
        candidates_token_count: u64,
        total_token_count: u64,
        thoughts_token_count: u64,
        tool_use_prompt_token_count: u64,
        cached_content_token_count: u64,
        prompt_tokens_details: Vec<ModalityTokenCount>,
        candidates_tokens_details: Vec<ModalityTokenCount>,
        tool_use_prompt_tokens_details: Vec<ModalityTokenCount>,
        cache_tokens_details: Vec<ModalityTokenCount>,
    }
    SafetyRating {
        category: HarmCategory,
        probability: HarmProbability,
        severity: HarmSeverity,
        probability_score: f64,
        severity_score: f64,
        blocked: bool,
    }
    PromptFeedback {
        block_reason: BlockReason,
        safety_ratings: Vec<SafetyRating>,
        block_reason_message: String,
    }
    CitationDate {
        year: i32,
        month: u32,
        day: u32,
    }
    Citation {
        start_index: u64,
        end_index: u64,
        uri: String,
        license: String,
        title: String,
        publication_date: CitationDate,
    }
    Segment {
        part_index: u64,
        start_index: u64,
        end_index: u64,
        text: String,
    }
    WebGroundingChunk {
        uri: String,
        title: String,
        domain: String,
    }
    GoogleMapsGroundingChunk {
        uri: String,
        title: String,
        text: String,
        place_id: String,
    }
    GroundingChunk {
        web: WebGroundingChunk,
        maps: GoogleMapsGroundingChunk,
    }
    GroundingSupport {
        segment: Segment,
        grounding_chunk_indices: Vec<u64>,
    }
    SearchEntrypoint {
        rendered_content: String,
    }
    GroundingMetadata {
        search_entry_point: SearchEntrypoint,
        grounding_chunks: Vec<GroundingChunk>,
        grounding_supports: Vec<GroundingSupport>,
        web_search_queries: Vec<String>,
        google_maps_widget_context_token: String,
    }
    UrlMetadata {
        retrieved_url: String,
        url_retrieval_status: UrlRetrievalStatus,
    }
    UrlContextMetadata {
        url_metadata: Vec<UrlMetadata>,
    }
    GenerateContentCandidate {
        index: usize,
        content: Content,
        finish_reason: FinishReason,
        finish_message: String,
        safety_ratings: Vec<SafetyRating>,
        citation_metadata: CitationMetadata,
        grounding_metadata: GroundingMetadata,
        url_context_metadata: UrlContextMetadata,
    }
    GenerateContentResponse {
        candidates: Vec<GenerateContentCandidate>,
        prompt_feedback: PromptFeedback,
        usage_metadata: UsageMetadata,
    }
    CountTokensResponse {
        total_tokens: u64,
        prompt_tokens_details: Vec<ModalityTokenCount>,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CitationMetadata {
    #[serde(alias = "citationSources")]
    pub citations: Vec<Citation>,
}

impl GenerateContentResponse {
    pub fn text(&self) -> Result<String, AIError> {
        self.joined_text(false)
    }

    pub fn thought_summary(&self) -> Result<Option<String>, AIError> {
        let thoughts = self.joined_text(true)?;
        Ok(Some(thoughts).filter(|thoughts| !thoughts.is_empty()))
    }

    pub fn inline_data_parts(&self) -> Result<Vec<&GenerativeContentBlob>, AIError> {
        let parts = self.first_parts()?.iter();
        Ok(parts.filter_map(|part| part.inline_data.as_ref()).collect())
    }

    pub fn function_calls(&self) -> Result<Vec<&FunctionCall>, AIError> {
        let parts = self.first_parts()?.iter();
        Ok(parts
            .filter_map(|part| part.function_call.as_ref())
            .collect())
    }

    pub(crate) fn first_candidate(&self) -> Option<&GenerateContentCandidate> {
        self.candidates.as_ref()?.first()
    }

    pub(crate) fn block_message(&self) -> Option<String> {
        let because = |reason: Option<&str>, message: Option<&String>| {
            let reason = reason.map(|reason| format!(" due to {reason}"));
            let message = message.map(|message| format!(": {message}"));
            reason.unwrap_or_default() + &message.unwrap_or_default()
        };
        if let Some(candidate) = self.first_candidate() {
            let reason = candidate.finish_reason.as_ref().filter(|reason| {
                matches!(reason, FinishReason::Recitation | FinishReason::Safety)
            })?;
            let why = because(Some(reason.as_str()), candidate.finish_message.as_ref());
            return Some(format!("the candidate was blocked{why}"));
        }
        let feedback = self.prompt_feedback.as_ref()?;
        let why = because(
            feedback.block_reason.as_ref().map(BlockReason::as_str),
            feedback.block_reason_message.as_ref(),
        );
        Some(format!("the response was blocked{why}"))
    }

    pub(crate) fn is_worth_yielding(&self) -> bool {
        self.first_candidate().is_some_and(|candidate| {
            let content = candidate.content.as_ref();
            content.is_some_and(|content| !content.parts.is_empty())
                || candidate.finish_reason.is_some()
                || candidate.citation_metadata.is_some()
                || candidate.url_context_metadata.is_some()
        })
    }

    pub(crate) fn map_google_ai(mut self) -> Result<Self, AIError> {
        for candidate in self.candidates.iter_mut().flatten() {
            let mut parts = candidate.content.iter().flat_map(|content| &content.parts);
            if parts.any(|part| part.video_metadata.is_some()) {
                return Err(AIError::new(
                    codes::UNSUPPORTED,
                    "the Gemini Developer API does not support videoMetadata",
                ));
            }
            complete_ratings(&mut candidate.safety_ratings);
        }
        if let Some(feedback) = &mut self.prompt_feedback {
            complete_ratings(&mut feedback.safety_ratings);
        }
        Ok(self)
    }

    pub(crate) fn aggregate(responses: &[Self]) -> Result<Self, AIError> {
        let mut whole = Self::default();
        let mut candidates: Vec<GenerateContentCandidate> = Vec::new();
        for response in responses {
            if response.prompt_feedback.is_some() {
                whole.prompt_feedback.clone_from(&response.prompt_feedback);
            }
            if response.usage_metadata.is_some() {
                whole.usage_metadata.clone_from(&response.usage_metadata);
            }
            for candidate in response.candidates.iter().flatten() {
                let index = candidate.index.unwrap_or(0);
                let known = candidates
                    .iter()
                    .position(|known| known.index == Some(index));
                let position = known.unwrap_or_else(|| {
                    candidates.push(GenerateContentCandidate {
                        index: Some(index),
                        ..GenerateContentCandidate::default()
                    });
                    candidates.len() - 1
                });
                candidates[position].merge(candidate)?;
            }
        }
        candidates.sort_by_key(|candidate| candidate.index);
        whole.candidates = Some(candidates).filter(|candidates| !candidates.is_empty());
        Ok(whole)
    }

    fn joined_text(&self, thought: bool) -> Result<String, AIError> {
        let parts = self.first_parts()?.iter();
        Ok(parts
            .filter(|part| part.is_thought() == thought)
            .filter_map(|part| part.text.as_deref())
            .collect())
    }

    fn first_parts(&self) -> Result<&[Part], AIError> {
        if let Some(blocked) = self.block_message() {
            let error = AIError::new(codes::RESPONSE_ERROR, blocked);
            return Err(error.with_data(CustomErrorData {
                response: Some(self.clone()),
                ..CustomErrorData::default()
            }));
        }
        let count = self.candidates.as_ref().map_or(0, Vec::len);
        if count > 1 {
            log(
                LogLevel::Warn,
                "firebase-ai",
                &format!("the response has {count} candidates; only the first one is read"),
            );
        }
        let content = self
            .first_candidate()
            .and_then(|first| first.content.as_ref());
        Ok(content.map_or(&[], |content| content.parts.as_slice()))
    }
}

impl GenerateContentCandidate {
    fn merge(&mut self, from: &Self) -> Result<(), AIError> {
        fn keep<T: Clone>(into: &mut Option<T>, from: &Option<T>) {
            if from.is_some() {
                into.clone_from(from);
            }
        }
        keep(&mut self.finish_reason, &from.finish_reason);
        keep(&mut self.finish_message, &from.finish_message);
        keep(&mut self.safety_ratings, &from.safety_ratings);
        keep(&mut self.citation_metadata, &from.citation_metadata);
        keep(&mut self.grounding_metadata, &from.grounding_metadata);
        if from.url_context_metadata != Some(UrlContextMetadata::default()) {
            keep(&mut self.url_context_metadata, &from.url_context_metadata);
        }
        let Some(content) = &from.content else {
            return Ok(());
        };
        let whole = self.content.get_or_insert_with(|| Content {
            role: Some(content.role.clone().unwrap_or(Role::Model)),
            parts: Vec::new(),
        });
        for part in &content.parts {
            if part.is_empty() {
                return Err(AIError::new(
                    codes::INVALID_CONTENT,
                    "the service sent a part that holds nothing",
                ));
            }
            if part.text.as_deref() != Some("") || part.thought_signature.is_some() {
                whole.parts.push(part.clone());
            }
        }
        Ok(())
    }
}

fn complete_ratings(ratings: &mut Option<Vec<SafetyRating>>) {
    for rating in ratings.iter_mut().flatten() {
        rating.severity.get_or_insert(HarmSeverity::Unsupported);
        rating.probability_score.get_or_insert(0.0);
        rating.severity_score.get_or_insert(0.0);
    }
}
