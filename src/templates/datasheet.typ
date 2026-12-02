// ============================================================================
// markdown-to-typst PDF template: datasheet.typ  (component datasheets)
//
// Written by markdown-to-typst into the template directory; never overwritten
// once it exists. Modelled on semiconductor datasheets: a single-column cover
// page (product name, one-line description, Features and Applications side by
// side, Description), two-column sans body text, parameter tables that span
// both columns, a running header with the document number and "page N / M",
// and the revision history on a last page.
//
// Every front matter key is shown. Markdown tables are drawn as full-width
// parameter tables (write Parameter / Min / Typ / Max / Unit as the columns);
// a table taller than `max-float-rows` rows stays in the column flow so it can
// break across pages instead of being clipped.
//
// Shared components (author list, features list, tables, ...) are imported
// from default.typ, so editing them there changes every template.
// ============================================================================

#import "default.typ": (
  accent-color, approval-table, as-array, author-block, author-names, bibliography-section, default-font-mono,
  default-font-sans, default-font-serif, features-list, index-terms-block, param-table-style, pick-label,
  revision-history-table, style-color, toc-page,
)

// --- Customize these ---------------------------------------------------------
#let body-size = 9pt
#let column-gutter = 14pt
#let page-margin = (x: 1.8cm, top: 2.4cm, bottom: 2.2cm)
// A table with more rows than this stays in the column flow.
#let max-float-rows = 24

// The bundle cover's numbered document list. Defined here, not imported from
// default.typ, so this template still compiles beside an older default.typ.
#let document-list(documents) = if documents != none and documents.len() > 0 {
  v(1.5em)
  set text(size: 9pt)
  stack(dir: ttb, spacing: 0.5em, ..documents.enumerate().map(((i, d)) => [#(i + 1). #d]))
}

#let present(x) = x != none and x.len() > 0

// --- Cover (page 1) ----------------------------------------------------------
#let datasheet-cover(
  title: none,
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
  abstract-text: none,
  index-terms: none,
  logo: none,
  style: none,
  lang: "ja",
) = {
  let accent = style-color(style, "accent-color", accent-color)
  let info = (
    if doc-id != none { doc-id },
    if version != none { version },
    if status != none { status },
    if date != none { date },
  ).filter(x => x != none)

  page(header: none)[
    #if logo != none or organization != none [
      #grid(
        columns: (1fr, 1fr),
        align: (left + horizon, right + horizon),
        if logo != none { image(if logo.starts-with("/") { logo } else { "/" + logo }, height: 1.4cm) },
        if organization != none { text(size: 11pt, tracking: 0.08em)[#organization] },
      )
      #v(1.2em)
    ]
    #text(size: 28pt, weight: "bold")[#title]
    #if subtitle != none [
      #v(0.5em)
      #text(size: 13pt)[#subtitle]
    ]
    #v(0.6em)
    #line(length: 100%, stroke: 1.5pt + accent)
    #if info.len() > 0 [
      #v(0.2em)
      #text(size: 9pt, fill: luma(90))[#info.join([ #sym.bullet ])]
    ]
    #if author != none [
      #v(0.8em)
      #align(left, author-block(author))
    ]
    #v(1.4em)
    #if present(features) or present(applications) {
      grid(
        columns: (1fr, 1fr),
        column-gutter: 20pt,
        features-list(features, title: pick-label(lang, "特長", "Features")),
        features-list(applications, title: pick-label(lang, "用途", "Applications")),
      )
    }
    #if abstract-text != none and abstract-text != "" [
      #v(1.2em)
      #strong(pick-label(lang, "概要", "Description")) \
      #abstract-text
    ]
    #index-terms-block(index-terms, lang: lang)
    #document-list(documents)
  ]
}

// --- Header / footer ---------------------------------------------------------
#let datasheet-header(title: none, doc-id: none) = {
  set text(size: 8pt, fill: luma(90))
  grid(
    columns: (1fr, auto),
    align: (left, right),
    [#strong(title)#if doc-id != none [ #h(0.8em) #doc-id]],
    context [#counter(page).display() / #counter(page).final().first()],
  )
  line(length: 100%, stroke: 0.5pt + luma(160))
}

#let datasheet-footer(organization: none, title: none, date: none) = {
  set text(size: 8pt, fill: luma(90))
  line(length: 100%, stroke: 0.5pt + luma(160))
  grid(
    columns: (1fr, auto),
    align: (left, right),
    [#sym.copyright #datetime.today().year() #if organization != none { organization } else { title }],
    [#date],
  )
}

// --- Full-width tables -------------------------------------------------------
// Rows of a table element: cells, counting the cells of header / footer groups.
#let table-row-count(t) = {
  let columns = if type(t.columns) == array { t.columns.len() } else if type(t.columns) == int { t.columns } else { 1 }
  let cells = t.children.map(c => if c.func() == table.header or c.func() == table.footer { c.children.len() } else { 1 }).sum(default: 0)
  calc.ceil(cells / calc.max(columns, 1))
}

#let has-auto-column(columns) = if type(columns) == array { columns.any(c => c == auto) } else { columns == auto }

// A table with every `auto` column replaced by `1fr`, so it fills its width.
#let stretch-columns(t) = {
  let fields = t.fields()
  let children = fields.remove("children")
  let columns = fields.columns
  fields.insert("columns", if type(columns) == int { columns * (1fr,) } else if type(columns) == array { columns.map(c => if c == auto { 1fr } else { c }) } else { (1fr,) })
  table(..fields, ..children)
}

#let spans-both-columns(content) = place(top, scope: "parent", float: true, clearance: 1.2em, content)

#let inside-table-figure = state("datasheet-inside-table-figure", false)

// --- Document entry point ----------------------------------------------------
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
  show-toc: false,
  toc-depth: 3,
  ..rest,
  doc,
) = {
  let date = if date == none { datetime.today().display("[year]-[month]-[day]") } else { date }
  let sans = as-array(font-sans)
  let mono = as-array(font-mono) + sans
  let accent = style-color(style, "accent-color", accent-color)

  set document(title: title, author: author-names(author))

  set page(
    paper: paper,
    margin: page-margin,
    header: datasheet-header(title: title, doc-id: doc-id),
    footer: datasheet-footer(organization: organization, title: title, date: date),
  )

  set text(lang: lang, font: sans, size: body-size)
  set par(justify: true, leading: if lang == "ja" { 0.8em } else { 0.6em }, spacing: 0.9em)
  set columns(gutter: column-gutter)

  set heading(numbering: "1.1")
  show heading: set text(font: sans, weight: "bold")
  show heading: set block(above: 1.2em, below: 0.6em)
  show heading.where(level: 1): set text(size: 12pt, fill: accent)
  show heading.where(level: 2): set text(size: 10.5pt)
  show heading.where(level: 3): set text(size: 9.5pt)

  show raw: set text(font: mono, size: 0.9em)
  show raw.where(block: true): block.with(width: 100%, fill: luma(245), inset: 6pt, radius: 2pt)
  show link: set text(fill: accent)

  // Parameter tables: grey header row, striped body rows, Min/Typ/Max/Unit.
  set table(..param-table-style(style: style), inset: (x: 5pt, y: 3.5pt))
  show table.cell.where(y: 0): strong
  set table.cell(breakable: false)
  set figure(gap: 0.8em)
  show figure.where(kind: image): set image(width: 100%)
  show figure.caption: it => context [
    #strong[#it.supplement #it.counter.display(it.numbering).]#h(0.4em)#it.body
  ]

  if show-cover {
    datasheet-cover(
      title: title,
      subtitle: subtitle,
      author: author,
      date: date,
      doc-id: doc-id,
      version: version,
      status: status,
      organization: organization,
      documents: documents,
      features: features,
      applications: applications,
      abstract-text: abstract-text,
      index-terms: index-terms,
      logo: logo,
      style: style,
      lang: lang,
    )
  }
  if show-toc {
    toc-page(title: pick-label(lang, "目次", "Contents"), depth: toc-depth)
  }

  // The body: two columns from the next page on.
  set page(columns: 2)

  {
    show figure.where(kind: table): it => {
      inside-table-figure.update(true)
      if it.body.func() == table and table-row-count(it.body) <= max-float-rows { spans-both-columns(it) } else { it }
      inside-table-figure.update(false)
    }
    show table: it => context {
      if has-auto-column(it.columns) {
        stretch-columns(it)
      } else if inside-table-figure.get() or table-row-count(it) > max-float-rows {
        it
      } else {
        spans-both-columns(it)
      }
    }
    doc
    bibliography-section(bibliography, lang)
  }

  // Revision history and approvals on a last, single-column page.
  if present(revision-history) or present(approvers) {
    page(columns: 1)[
      #revision-history-table(revision-history, lang: lang, style: style)
      #approval-table(approvers, lang: lang, style: style)
    ]
  }
}
