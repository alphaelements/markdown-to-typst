// ============================================================================
// markdown-to-typst PDF template: design.typ  (design documents)
//
// Written by markdown-to-typst into the template directory; never overwritten
// once it exists. Differences from default.typ: the cover carries a
// document-info table and approval boxes (prepared / checked / approved, with
// room to sign), the revision history comes right after the cover, the running
// header shows document id, title and "page N / M", the footer shows version
// and date, tables have a grey header row and striped rows, and headings are
// numbered down to level 4 (1.1.1.1).
//
// The table of contents, the shared components (approval table, revision
// history, author names, front extras, logo, bibliography) are imported from
// default.typ, so editing those there changes every template. To give the
// design template its own, define a function of the same name below instead
// of importing it.
// ============================================================================

#import "default.typ": (
  accent-color, approval-table, as-array, author-names, bibliography-section, default-font-mono, default-font-sans,
  default-font-serif, front-extras, logo-image, pick-label, revision-history-table, style-color, table-header-fill,
  table-stripe-fill, toc-page,
)

// The bundle cover's numbered document list. Defined here, not imported from
// default.typ, so this template still compiles beside an older default.typ.
#let document-list(documents) = if documents != none and documents.len() > 0 {
  v(2.5em)
  set text(size: 10.5pt)
  align(center, stack(dir: ttb, spacing: 0.6em, ..documents.enumerate().map(((i, d)) => [#(i + 1). #d])))
}

// The approval boxes. Without `approvers` there are three empty boxes:
// prepared / checked / approved.
#let design-approvals(approvers, lang, style: none) = {
  let roles = pick-label(lang, ("作成", "確認", "承認"), ("Prepared", "Checked", "Approved"))
  let boxes = if approvers == none or approvers.len() == 0 {
    roles.map(r => (role: r, name: none))
  } else {
    approvers
  }
  approval-table(boxes, style: style)
}

// Running header: document id (left), title (centre), page N / M (right).
#let design-header(title: none, doc-id: none) = {
  set text(size: 9pt, fill: luma(90))
  grid(
    columns: (auto, 1fr, auto),
    align: (left, center, right),
    [#doc-id],
    [#title],
    context [#counter(page).display() / #counter(page).final().first()],
  )
  line(length: 100%, stroke: 0.5pt + luma(160))
}

// Footer: version (left), date (right).
#let design-footer(version: none, date: none) = {
  set text(size: 9pt, fill: luma(90))
  grid(columns: (1fr, 1fr), align: (left, right), [#version], [#date])
}

#let design-cover(
  title: none,
  subtitle: none,
  author: none,
  date: none,
  doc-id: none,
  version: none,
  status: none,
  organization: none,
  documents: none,
  logo: none,
  approvers: none,
  lang: "ja",
  style: none,
) = {
  let rows = ()
  if organization != none { rows += (strong(pick-label(lang, "組織", "Organization")), organization) }
  if doc-id != none { rows += (strong(pick-label(lang, "文書番号", "Document ID")), doc-id) }
  if version != none { rows += (strong(pick-label(lang, "版数", "Version")), version) }
  if status != none { rows += (strong(pick-label(lang, "状態", "Status")), status) }
  if author != none { rows += (strong(pick-label(lang, "作成者", "Author")), author-names(author).join(", ")) }
  if date != none { rows += (strong(pick-label(lang, "日付", "Date")), date) }

  page(
    margin: (x: 2.5cm, y: 3cm),
    header: none,
    footer: none,
  )[
    #align(center)[
      #if logo != none [
        #logo-image(logo)
        #v(2em)
      ]
      #v(3em)
      #text(size: 24pt, weight: "bold")[#title]
      #if subtitle != none [
        #v(0.8em)
        #text(size: 14pt)[#subtitle]
      ]
      #if rows.len() > 0 [
        #v(3em)
        #table(
          columns: (auto, auto),
          stroke: 0.5pt + luma(170),
          fill: (col, _) => if col == 0 { style-color(style, "table-header-fill", table-header-fill) } else { none },
          align: left,
          inset: 6pt,
          ..rows
        )
      ]
      #document-list(documents)
    ]
    #v(1fr)
    #design-approvals(approvers, lang, style: style)
    // The header is laid out at the top of a page, before an `update(1)` placed
    // on the page itself would apply, so reset to 0 here: the next page is 1.
    #counter(page).update(0)
  ]
}

#let conf(
  title: "Untitled",
  subtitle: none,
  author: none,
  date: none,
  doc-id: none,
  version: none,
  status: none,
  organization: none,
  documents: none,
  features: none,
  applications: none,
  approvers: none,
  revision-history: none,
  abstract-text: none,
  index-terms: none,
  bibliography: none,
  logo: none,
  style: none,
  lang: "ja",
  paper: "a4",
  font-sans: default-font-sans,
  font-serif: default-font-serif,
  font-mono: default-font-mono,
  show-cover: true,
  show-toc: true,
  toc-depth: 4,
  ..rest,
  doc,
) = {
  let date = if date == none { datetime.today().display("[year]-[month]-[day]") } else { date }
  let sans = as-array(font-sans)
  let mono = as-array(font-mono) + sans

  set document(title: title, author: author-names(author))

  set page(
    paper: paper,
    margin: (x: 2.2cm, top: 2.8cm, bottom: 2.5cm),
    header: design-header(title: title, doc-id: doc-id),
    footer: design-footer(version: version, date: date),
  )

  set text(lang: lang, font: sans, size: 10pt)
  set par(justify: true, leading: 0.7em, spacing: 0.9em)

  set heading(numbering: "1.1.1.1")
  show heading: set text(font: sans, weight: "bold")
  show heading: set block(above: 1.3em, below: 0.7em)
  show heading.where(level: 1): set text(size: 17pt)
  show heading.where(level: 2): set text(size: 13pt)
  show heading.where(level: 3): set text(size: 11pt)

  show raw: set text(font: mono, size: 0.9em)
  show raw.where(block: true): block.with(width: 100%, fill: luma(245), inset: 8pt, radius: 3pt)
  show link: set text(fill: style-color(style, "accent-color", accent-color))
  let header-fill = style-color(style, "table-header-fill", table-header-fill)
  let stripe-fill = style-color(style, "table-stripe-fill", table-stripe-fill)
  set table(
    stroke: 0.5pt + luma(170),
    inset: 6pt,
    fill: (_, row) => if row == 0 { header-fill } else if calc.even(row) { stripe-fill } else { none },
  )

  if show-cover {
    design-cover(
      title: title,
      subtitle: subtitle,
      author: author,
      date: date,
      doc-id: doc-id,
      version: version,
      status: status,
      organization: organization,
      documents: documents,
      logo: logo,
      approvers: approvers,
      lang: lang,
      style: style,
    )
  }
  if revision-history != none and revision-history.len() > 0 {
    revision-history-table(revision-history, lang, style: style)
    pagebreak()
  }
  if show-toc {
    toc-page(title: pick-label(lang, "目次", "Contents"), depth: toc-depth)
  }
  front-extras(
    lang: lang,
    style: style,
    features: features,
    applications: applications,
    abstract-text: abstract-text,
    index-terms: index-terms,
    approvers: if show-cover { none } else { approvers },
    revision-history: none,
  )

  doc
  bibliography-section(bibliography, lang)
}
