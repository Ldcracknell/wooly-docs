//! Built-in starter document templates for Wooly Docs.

use crate::document::{
    Block, BlockStyle, Document, ListKind, PageSetup, ParagraphBlock, Run, TableBlock, TableCell,
    TextAlign, TextFormat,
};

/// Starter document template presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocTemplate {
    Blank,
    Welcome,
    MeetingNotes,
    TechSpec,
    Essay,
    ProjectProposal,
    Resume,
}

impl DocTemplate {
    pub const ALL: [Self; 7] = [
        Self::Blank,
        Self::Welcome,
        Self::MeetingNotes,
        Self::TechSpec,
        Self::Essay,
        Self::ProjectProposal,
        Self::Resume,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blank => "Blank Document",
            Self::Welcome => "Welcome Showcase",
            Self::MeetingNotes => "Meeting Notes",
            Self::TechSpec => "Technical Spec",
            Self::Essay => "Academic Essay",
            Self::ProjectProposal => "Project Proposal",
            Self::Resume => "Resume",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Blank => "A clean, empty page ready for writing.",
            Self::Welcome => {
                "A concise showcase of Wooly Docs typography, lists, tables, and shortcuts."
            }
            Self::MeetingNotes => {
                "Structured agenda, attendees, discussion notes, and action checklist."
            }
            Self::TechSpec => {
                "Engineering design document with goals, architecture, API, and rollout plan."
            }
            Self::Essay => "Long-form double-spaced academic essay layout with citations section.",
            Self::ProjectProposal => {
                "Executive summary, objectives, timeline table, and risk assessment."
            }
            Self::Resume => "Clean, modern single-page professional resume layout.",
        }
    }

    pub fn create(&self) -> Document {
        match self {
            Self::Blank => Document::new_blank(),
            Self::Welcome => build_welcome(),
            Self::MeetingNotes => build_meeting_notes(),
            Self::TechSpec => build_tech_spec(),
            Self::Essay => build_essay(),
            Self::ProjectProposal => build_project_proposal(),
            Self::Resume => build_resume(),
        }
    }
}

fn bold_fmt() -> TextFormat {
    TextFormat {
        bold: true,
        ..TextFormat::default()
    }
}

fn italic_fmt() -> TextFormat {
    TextFormat {
        italic: true,
        ..TextFormat::default()
    }
}

fn code_fmt() -> TextFormat {
    TextFormat {
        code: true,
        ..TextFormat::default()
    }
}

fn highlight_fmt() -> TextFormat {
    TextFormat {
        highlight: Some([254, 240, 138, 255]),
        ..TextFormat::default()
    }
}

fn link_fmt(url: &str) -> TextFormat {
    TextFormat {
        underline: true,
        color: Some([37, 99, 235, 255]),
        link: Some(url.to_string()),
        ..TextFormat::default()
    }
}

fn muted_fmt() -> TextFormat {
    TextFormat {
        color: Some([107, 114, 128, 255]),
        ..TextFormat::default()
    }
}

fn para(style: BlockStyle, runs: Vec<Run>) -> Block {
    Block::Paragraph(ParagraphBlock::with_runs(style, runs))
}

fn list_item(list: ListKind, runs: Vec<Run>) -> Block {
    let mut p = ParagraphBlock::with_runs(BlockStyle::Normal, runs);
    p.list = list;
    p.space_after = 3.0;
    Block::Paragraph(p)
}

fn table_from_rows(rows: &[&[&str]], header_row: bool) -> Block {
    let num_cols = rows.first().map(|r| r.len()).unwrap_or(1).max(1);
    let mut table_rows = Vec::with_capacity(rows.len());
    for (ri, r) in rows.iter().enumerate() {
        let mut row = Vec::with_capacity(num_cols);
        for ci in 0..num_cols {
            let text = r.get(ci).copied().unwrap_or("");
            row.push(TableCell {
                text: text.to_string(),
                align: TextAlign::Left,
                bold: header_row && ri == 0,
                bg_color: if header_row && ri == 0 {
                    Some([243, 244, 246, 255])
                } else {
                    None
                },
            });
        }
        table_rows.push(row);
    }
    Block::Table(TableBlock {
        rows: table_rows,
        header_row,
        col_weights: vec![1.0; num_cols],
    })
}

fn build_welcome() -> Document {
    let mut code_block = ParagraphBlock::new(
        BlockStyle::CodeBlock,
        "// Fast, native rich-text editing\nfn write_clearly(topic: &str) -> String {\n    format!(\"Drafting {topic} in Wooly Docs\")\n}",
    );
    code_block.code_language = "rust".to_string();

    let mut doc = Document::new_blank();
    doc.title = "Welcome to Wooly Docs".to_string();
    doc.blocks = vec![
        Block::heading(0, "Welcome to Wooly Docs"),
        Block::Paragraph(ParagraphBlock::new(
            BlockStyle::Subtitle,
            "A crisp, native rich-text document editor built for distraction-free writing.",
        )),
        Block::HorizontalRule,
        Block::heading(1, "Rich Typography & Inline Formatting"),
        para(
            BlockStyle::Normal,
            vec![
                Run::plain("Write naturally with "),
                Run::styled("bold emphasis", bold_fmt()),
                Run::plain(", "),
                Run::styled("subtle italics", italic_fmt()),
                Run::plain(", "),
                Run::styled("inline_code()", code_fmt()),
                Run::plain(", "),
                Run::styled("warm highlights", highlight_fmt()),
                Run::plain(", and clickable "),
                Run::styled("web links", link_fmt("https://github.com")),
                Run::plain(". Switch effortlessly between Paginated and Pageless views, or toggle White, Sepia, and Dark paper themes."),
            ],
        ),
        Block::Paragraph(ParagraphBlock::new(
            BlockStyle::Quote,
            "“Clarity of layout invites clarity of thought — every shortcut stays out of your way until you need it.”",
        )),
        Block::heading(2, "Lists & Interactive Checklists"),
        list_item(
            ListKind::Bullet,
            vec![
                Run::styled("Markdown live triggers: ", bold_fmt()),
                Run::plain("type "),
                Run::styled("# ", code_fmt()),
                Run::plain("for headings, "),
                Run::styled("- ", code_fmt()),
                Run::plain("for bullets, or "),
                Run::styled("> ", code_fmt()),
                Run::plain("for block quotes."),
            ],
        ),
        list_item(
            ListKind::Bullet,
            vec![
                Run::styled("Structured export: ", bold_fmt()),
                Run::plain("save natively as "),
                Run::styled(".wdoc", code_fmt()),
                Run::plain(" or export to Markdown, HTML, and plain text."),
            ],
        ),
        list_item(
            ListKind::Checklist { checked: true },
            vec![Run::plain("Explore the outline sidebar and live word statistics")],
        ),
        list_item(
            ListKind::Checklist { checked: false },
            vec![Run::plain("Press Ctrl+N anytime to start a fresh blank document")],
        ),
        Block::heading(2, "Quick Reference"),
        table_from_rows(
            &[
                &["Feature", "Shortcut", "Markdown Trigger"],
                &["Bold / Italic", "Ctrl+B / Ctrl+I", "Toolbar or shortcut"],
                &["Headings 1–4", "Style menu", "# .. #### + Space"],
                &["Checklist / Code", "List / Style menu", "[] + Space / ``` + Enter"],
            ],
            true,
        ),
        Block::heading(3, "Embedded Code Blocks"),
        Block::Paragraph(code_block),
        Block::paragraph(""),
    ];
    doc
}

fn build_meeting_notes() -> Document {
    let mut doc = Document::new_blank();
    doc.title = "Meeting Notes".to_string();
    doc.blocks = vec![
        Block::heading(0, "Weekly Team Sync"),
        para(
            BlockStyle::Subtitle,
            vec![Run::styled("Date · Project · Facilitator", muted_fmt())],
        ),
        table_from_rows(
            &[
                &["Date", "Location / Link", "Attendees"],
                &["YYYY-MM-DD", "Conference Room / Call", "Alex, Jordan, Sam"],
            ],
            true,
        ),
        Block::heading(1, "Agenda"),
        list_item(
            ListKind::Numbered,
            vec![Run::plain("Review milestones from last week")],
        ),
        list_item(
            ListKind::Numbered,
            vec![Run::plain("Walk through blockers and dependencies")],
        ),
        list_item(
            ListKind::Numbered,
            vec![Run::plain("Confirm priorities for the upcoming sprint")],
        ),
        Block::heading(1, "Discussion Notes"),
        list_item(
            ListKind::Bullet,
            vec![
                Run::styled("Progress: ", bold_fmt()),
                Run::plain("Summarize key wins, metrics, or shipped updates."),
            ],
        ),
        list_item(
            ListKind::Bullet,
            vec![
                Run::styled("Decisions: ", bold_fmt()),
                Run::plain("Capture agreements made during the meeting so everyone stays aligned."),
            ],
        ),
        Block::heading(1, "Action Items"),
        list_item(
            ListKind::Checklist { checked: false },
            vec![
                Run::styled("@Owner — ", bold_fmt()),
                Run::plain("Draft follow-up plan and share by Friday"),
            ],
        ),
        list_item(
            ListKind::Checklist { checked: false },
            vec![
                Run::styled("@Owner — ", bold_fmt()),
                Run::plain("Review open design questions and schedule deep dive"),
            ],
        ),
    ];
    doc
}

fn build_tech_spec() -> Document {
    let mut code = ParagraphBlock::new(
        BlockStyle::CodeBlock,
        "POST /v1/documents/{id}/export\nContent-Type: application/json\n\n{ \"format\": \"markdown\", \"include_images\": true }",
    );
    code.code_language = "http".to_string();

    let mut doc = Document::new_blank();
    doc.title = "Technical Specification".to_string();
    doc.blocks = vec![
        Block::heading(0, "Technical Design Specification"),
        para(
            BlockStyle::Subtitle,
            vec![Run::styled("Status: Draft · Author: Engineering Team · Version 1.0", muted_fmt())],
        ),
        Block::Paragraph(ParagraphBlock::new(
            BlockStyle::Callout,
            "Summary: Briefly describe the problem being solved, the proposed architecture, and expected user impact.",
        )),
        Block::heading(1, "1. Context & Goals"),
        Block::paragraph(
            "Outline the motivation for this change, current limitations, and measurable success criteria.",
        ),
        list_item(
            ListKind::Bullet,
            vec![
                Run::styled("Goal: ", bold_fmt()),
                Run::plain("Deliver sub-50ms interactive performance with predictable memory usage."),
            ],
        ),
        list_item(
            ListKind::Bullet,
            vec![
                Run::styled("Non-goal: ", bold_fmt()),
                Run::plain("Real-time multi-user CRDT sync in phase one."),
            ],
        ),
        Block::heading(1, "2. Proposed Architecture"),
        Block::paragraph(
            "Describe the core modules, data flow, persistence format, and failure modes.",
        ),
        Block::heading(2, "API & Data Contract"),
        Block::Paragraph(code),
        Block::heading(1, "3. Rollout & Verification Plan"),
        table_from_rows(
            &[
                &["Phase", "Scope", "Exit Criteria"],
                &["Phase 1", "Internal dogfooding", "Zero crashes across core workflows"],
                &["Phase 2", "Beta release", "P99 latency within target budget"],
                &["Phase 3", "General availability", "Documentation and migration complete"],
            ],
            true,
        ),
        Block::heading(1, "4. Open Questions"),
        list_item(
            ListKind::Checklist { checked: false },
            vec![Run::plain("Confirm backward-compatibility requirements for older files")],
        ),
    ];
    doc
}

fn build_essay() -> Document {
    let mut doc = Document::new_blank();
    doc.title = "Academic Essay".to_string();
    doc.page_setup = PageSetup {
        default_font_size: 12.0,
        ..PageSetup::default()
    };

    let mut title = ParagraphBlock::new(BlockStyle::Title, "Title of Your Essay");
    title.align = TextAlign::Center;

    let mut byline = ParagraphBlock::with_runs(
        BlockStyle::Subtitle,
        vec![Run::styled(
            "Author Name · Course / Department · Date",
            muted_fmt(),
        )],
    );
    byline.align = TextAlign::Center;

    let mut body1 = ParagraphBlock::new(
        BlockStyle::Normal,
        "Begin with a clear introduction that frames the central question, provides essential context, and concludes with a focused thesis statement guiding the rest of your argument.",
    );
    body1.line_spacing = 2.0;

    let mut body2 = ParagraphBlock::new(
        BlockStyle::Normal,
        "Develop each supporting claim in its own paragraph, grounding analysis in primary sources, concrete evidence, and thoughtful engagement with counterarguments.",
    );
    body2.line_spacing = 2.0;

    let mut body3 = ParagraphBlock::new(
        BlockStyle::Normal,
        "Conclude by synthesizing your findings without simply repeating earlier sentences, highlighting broader implications and avenues for further inquiry.",
    );
    body3.line_spacing = 2.0;

    doc.blocks = vec![
        Block::Paragraph(title),
        Block::Paragraph(byline),
        Block::heading(1, "Introduction"),
        Block::Paragraph(body1),
        Block::heading(1, "Analysis & Discussion"),
        Block::Paragraph(body2),
        Block::Paragraph(ParagraphBlock::new(
            BlockStyle::Quote,
            "“Insert a pivotal quotation or primary-source excerpt here to anchor your discussion.”",
        )),
        Block::heading(1, "Conclusion"),
        Block::Paragraph(body3),
        Block::HorizontalRule,
        Block::heading(2, "References"),
        list_item(
            ListKind::Numbered,
            vec![Run::plain("Author, A. (Year). Title of Work. Publisher.")],
        ),
    ];
    doc
}

fn build_project_proposal() -> Document {
    let mut doc = Document::new_blank();
    doc.title = "Project Proposal".to_string();
    doc.blocks = vec![
        Block::heading(0, "Project Proposal"),
        para(
            BlockStyle::Subtitle,
            vec![Run::styled("Prepared for Stakeholders · Q1 Initiative", muted_fmt())],
        ),
        Block::heading(1, "Executive Summary"),
        Block::paragraph(
            "Present a concise overview of the opportunity, the recommended solution, and the expected return on investment.",
        ),
        Block::heading(1, "Key Objectives"),
        list_item(
            ListKind::Bullet,
            vec![
                Run::styled("User Value: ", bold_fmt()),
                Run::plain("Reduce workflow friction by streamlining daily document creation."),
            ],
        ),
        list_item(
            ListKind::Bullet,
            vec![
                Run::styled("Reliability: ", bold_fmt()),
                Run::plain("Improve stability and cut maintenance overhead across platforms."),
            ],
        ),
        Block::heading(1, "Milestones & Deliverables"),
        table_from_rows(
            &[
                &["Milestone", "Target Date", "Deliverable"],
                &["Discovery", "Week 2", "Approved requirements & wireframes"],
                &["Implementation", "Week 6", "Feature-complete build with tests"],
                &["Launch", "Week 8", "Production rollout & retrospective"],
            ],
            true,
        ),
        Block::heading(1, "Risks & Mitigations"),
        Block::Paragraph(ParagraphBlock::new(
            BlockStyle::Callout,
            "Key Risk: Scope expansion during implementation. Mitigation: Lock Phase 1 deliverables early and track stretch items separately.",
        )),
        Block::heading(1, "Approval"),
        list_item(
            ListKind::Checklist { checked: false },
            vec![Run::plain("Stakeholder sign-off on scope, timeline, and resources")],
        ),
    ];
    doc
}

fn build_resume() -> Document {
    let mut doc = Document::new_blank();
    doc.title = "Resume".to_string();
    doc.page_setup = PageSetup {
        margin_top: 54.0,
        margin_bottom: 54.0,
        margin_left: 60.0,
        margin_right: 60.0,
        show_page_numbers: false,
        show_footer: false,
        ..PageSetup::default()
    };

    let mut name = ParagraphBlock::new(BlockStyle::Title, "Jordan Rivera");
    name.space_after = 2.0;

    let mut contact = ParagraphBlock::with_runs(
        BlockStyle::Normal,
        vec![
            Run::styled("Senior Software Engineer · Seattle, WA · ", muted_fmt()),
            Run::styled("jordan@example.com", link_fmt("mailto:jordan@example.com")),
            Run::styled(" · ", muted_fmt()),
            Run::styled("github.com/jrivera", link_fmt("https://github.com")),
        ],
    );
    contact.space_after = 6.0;

    doc.blocks = vec![
        Block::Paragraph(name),
        Block::Paragraph(contact),
        Block::HorizontalRule,
        Block::heading(2, "Summary"),
        Block::paragraph(
            "Systems-minded software engineer with 7+ years of experience building high-performance desktop applications, developer tools, and intuitive user interfaces in Rust and TypeScript.",
        ),
        Block::heading(2, "Experience"),
        para(
            BlockStyle::Heading3,
            vec![
                Run::plain("Senior Software Engineer — Acme Tools "),
                Run::styled("(2022 – Present)", muted_fmt()),
            ],
        ),
        list_item(
            ListKind::Bullet,
            vec![Run::plain("Architected a native rich-text rendering engine cutting frame times by 60%.")],
        ),
        list_item(
            ListKind::Bullet,
            vec![Run::plain("Led migration to an automated regression test suite with 95% core coverage.")],
        ),
        para(
            BlockStyle::Heading3,
            vec![
                Run::plain("Software Engineer — Northstar Labs "),
                Run::styled("(2019 – 2022)", muted_fmt()),
            ],
        ),
        list_item(
            ListKind::Bullet,
            vec![Run::plain("Built cross-platform file import/export pipelines for Markdown, HTML, and ZIP formats.")],
        ),
        Block::heading(2, "Skills"),
        para(
            BlockStyle::Normal,
            vec![
                Run::styled("Languages: ", bold_fmt()),
                Run::plain("Rust, TypeScript, Python, SQL · "),
                Run::styled("Frameworks: ", bold_fmt()),
                Run::plain("egui, wgpu, React, Node.js"),
            ],
        ),
        Block::heading(2, "Education"),
        para(
            BlockStyle::Normal,
            vec![
                Run::styled("B.S. in Computer Science — ", bold_fmt()),
                Run::plain("University of Washington"),
            ],
        ),
    ];
    doc
}
