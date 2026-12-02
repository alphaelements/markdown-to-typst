// ============================================================================
// markdown-to-typst PDF template: default.typ  (general purpose)
//
// This file was written by markdown-to-typst into the template directory of
// your project. It is YOUR file: it is never overwritten once it exists. Edit
// it freely (or delete it to get a fresh copy on the next export).
//
// How it is used
//   markdown-to-typst generates `<output_dir>/<slug>.typ` from the Markdown
//   document. That file starts with
//
//       #import "/<template_dir>/default.typ": conf
//       #show: conf.with(title: "...", author: "...", date: "...", ...)
//
//   followed by the converted body. Everything about page layout therefore
//   lives here, never in the generated file.
//
// Structure (each section is a separate function so you can override one
// without touching the others; `report.typ` and `spec.typ` re-use them):
//   - shared components   approval-table, revision-history-table,
//                  author-block, features-list, abstract-block,
//                  index-terms-block, param-table-style
//   - cover-page   title / subtitle / author / date / doc-id / version /
//                  status / organization / logo / documents (bundle contents)
//   - front-extras features / applications / abstract / index terms /
//                  approvers / revision history, after the table of contents
//   - toc-page     automatic table of contents
//   - page-header  running header (title + date)
//   - page-footer  page number
//   - conf         assembles the above and defines text / heading / code /
//                  table styles via #set and #show rules
//
// Every front matter key reaches `conf` and every template shows every key;
// templates differ only in where and how. `..rest` absorbs keys this file does
// not know yet, so a newer markdown-to-typst never breaks it.
// ============================================================================

// Font candidates, in preference order. markdown-to-typst detects the installed
// families (`typst fonts`) and passes the ones it found as `font-sans` /
// `font-serif`; these lists are only the fallback when this template is
// compiled by hand.
#let default-font-sans = ("Noto Sans CJK JP", "IPAexGothic", "IPAGothic", "Hiragino Sans", "Yu Gothic")
#let default-font-serif = ("Noto Serif CJK JP", "IPAexMincho", "IPAMincho", "Hiragino Mincho ProN", "Yu Mincho")
#let default-font-mono = ("DejaVu Sans Mono",)

// Accept either a single family name or an array of names.
#let as-array(x) = if type(x) == array { x } else { (x,) }

// --- Customize these ---------------------------------------------------------
// The `style` front matter key overrides them per document.
#let accent-color = rgb("#1a5fb4")
#let table-header-fill = luma(235)
#let table-stripe-fill = luma(248)

// Typst's own `bibliography` is shadowed by conf's `bibliography` parameter.
#let typst-bibliography = bibliography

// `style` is `none` or a dictionary with any of `accent-color`,
// `table-header-fill`, `table-stripe-fill` (colour strings such as "#ff0000").
#let style-color(style, key, fallback) = if style != none and style.at(key, default: none) != none {
  rgb(style.at(key))
} else {
  fallback
}

#let has-table-style(style) = style != none and (
  style.at("table-header-fill", default: none) != none or style.at("table-stripe-fill", default: none) != none
)

// --- Shared components -------------------------------------------------------
// Used by every built-in template. Each shows nothing for `none` or an empty
// list. `lang` ("ja" / "en") switches the labels. Optional arguments after the
// main one may be given by position (`abstract-block(text, "en")`) or by name
// (`abstract-block(text, lang: "en")`).
#let pick-label(lang, ja, en) = if lang == "ja" { ja } else { en }

#let optional-arg(args, name, index, default) = if args.pos().len() > index {
  args.pos().at(index)
} else {
  args.named().at(name, default: default)
}

// Table arguments for a parameter table: `table(..param-table-style(), ...)`.
// Header row and every other body row are shaded.
#let param-table-style(style: none) = {
  let header-fill = style-color(style, "table-header-fill", table-header-fill)
  let stripe-fill = style-color(style, "table-stripe-fill", table-stripe-fill)
  (
    stroke: 0.5pt + luma(170),
    inset: 6pt,
    fill: (_, row) => if row == 0 { header-fill } else if calc.even(row) { stripe-fill } else { none },
  )
}

// Names of the authors as an array of strings, whatever shape `author` has.
#let author-names(author) = if author == none {
  ()
} else if type(author) == str {
  (author,)
} else {
  author.map(a => if type(a) == dictionary { a.name } else { a })
}

// One author (a string or a dictionary), or several, centred.
#let author-block(authors) = if authors == none {
  none
} else if type(authors) == str {
  text(size: 13pt)[#authors]
} else if authors.len() == 0 {
  none
} else {
  let cell(a) = if type(a) == dictionary {
    stack(
      spacing: 0.35em,
      text(size: 12pt, weight: "bold")[#a.name],
      ..if a.at("affiliation", default: none) != none { (text(size: 10pt)[#a.affiliation],) } else { () },
      ..if a.at("email", default: none) != none { (text(size: 9pt)[#a.email],) } else { () },
    )
  } else {
    text(size: 12pt, weight: "bold")[#a]
  }
  align(center, grid(columns: calc.min(authors.len(), 3) * (auto,), column-gutter: 2em, row-gutter: 1em, ..authors.map(cell)))
}

// `features-list(items, title)`; no heading when `title` is `none`.
#let features-list(items, ..args) = if items != none and items.len() > 0 {
  let title = optional-arg(args, "title", 0, none)
  if title != none { block(above: 1.2em, below: 0.6em, strong(title)) }
  list(..items)
}

// `abstract-block(text, lang)`.
#let abstract-block(text, ..args) = if text != none and text != "" {
  let lang = optional-arg(args, "lang", 0, "ja")
  block(width: 100%, inset: (x: 1.5em, y: 0.8em), stroke: (left: 2pt + accent-color), [
    #strong(pick-label(lang, "概要", "Abstract")) \
    #text
  ])
}

// `index-terms-block(terms, lang)`.
#let index-terms-block(terms, ..args) = if terms != none and terms.len() > 0 {
  let lang = optional-arg(args, "lang", 0, "ja")
  block(above: 1em, [#strong(pick-label(lang, "キーワード", "Index Terms")): #terms.join(", ")])
}

// `approval-table(approvers, lang, style: none)`; the "Approval" heading is
// drawn only when `lang` is given.
#let approval-table(approvers, ..args) = if approvers != none and approvers.len() > 0 {
  let lang = optional-arg(args, "lang", 0, none)
  let style = args.named().at("style", default: none)
  if lang != none { block(above: 1.2em, below: 0.6em, strong(pick-label(lang, "承認", "Approval"))) }
  let columns = approvers.len() * (1fr,)
  table(
    columns: columns,
    align: center + horizon,
    stroke: 0.5pt + luma(170),
    fill: (_, row) => if row == 0 { style-color(style, "table-header-fill", table-header-fill) } else { none },
    ..approvers.map(a => strong(a.role)),
    ..approvers.map(_ => block(height: 2cm)),
    ..approvers.map(a => if a.at("name", default: none) == none { "" } else { a.name }),
  )
}

// `revision-history-table(entries, lang, style: none)`.
#let revision-history-table(entries, ..args) = if entries != none and entries.len() > 0 {
  let lang = optional-arg(args, "lang", 0, "ja")
  let style = args.named().at("style", default: none)
  block(above: 1.2em, below: 0.6em, strong(pick-label(lang, "改訂履歴", "Revision History")))
  table(
    columns: (auto, auto, auto, 1fr),
    ..param-table-style(style: style),
    table.header(..pick-label(lang, ("版数", "日付", "改訂者", "改訂内容"), ("Version", "Date", "Author", "Description")).map(strong)),
    ..entries.map(e => (e.version, e.date, e.author, e.description)).flatten(),
  )
}

// Everything the cover does not carry, as one block after the table of
// contents. Draws nothing, not even a page break, when all of it is `none`.
#let front-extras(
  lang: "ja",
  style: none,
  features: none,
  applications: none,
  abstract-text: none,
  index-terms: none,
  approvers: none,
  revision-history: none,
) = {
  let present(x) = x != none and x.len() > 0
  if present(features) or present(applications) or present(abstract-text) or present(index-terms) or present(approvers) or present(revision-history) {
    abstract-block(abstract-text, lang: lang)
    index-terms-block(index-terms, lang: lang)
    features-list(features, title: pick-label(lang, "特長", "Features"))
    features-list(applications, title: pick-label(lang, "用途", "Applications"))
    revision-history-table(revision-history, lang: lang, style: style)
    approval-table(approvers, lang: lang, style: style)
    pagebreak(weak: true)
  }
}

// A logo image, `path` relative to the project root (or root-absolute).
#let logo-image(path, height: 1.6cm) = if path != none {
  align(center, image(if path.starts-with("/") { path } else { "/" + path }, height: height))
}

// The `bibliography` file, listed in full, at the end of the document.
#let bibliography-section(path, lang) = if path != none {
  typst-bibliography(
    if path.starts-with("/") { path } else { "/" + path },
    title: pick-label(lang, "参考文献", "References"),
    full: true,
  )
}

// --- Bundle document list ---------------------------------------------------
// The titles of the documents merged into a bundle PDF (`documents` in
// `conf`), numbered, for the cover. Shows nothing for a single document.
#let document-list(documents) = if documents != none and documents.len() > 0 {
  v(2.5em)
  set text(size: 10.5pt)
  align(center, stack(dir: ttb, spacing: 0.6em, ..documents.enumerate().map(((i, d)) => [#(i + 1). #d])))
}

// --- Cover ------------------------------------------------------------------
#let cover-page(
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
) = page(
  margin: (x: 2.5cm, y: 3cm),
  header: none,
  footer: none,
)[
  #align(center + horizon)[
    #if logo != none [
      #logo-image(logo)
      #v(2em)
    ]
    #if organization != none [
      #text(size: 13pt, tracking: 0.1em)[#organization]
      #v(3em)
    ]
    #text(size: 26pt, weight: "bold")[#title]
    #if subtitle != none [
      #v(0.8em)
      #text(size: 14pt)[#subtitle]
    ]
    #v(4em)
    #if author != none [
      #author-block(author) \
    ]
    #if date != none [
      #text(size: 12pt)[#date] \
    ]
    #if doc-id != none or version != none or status != none [
      #v(2em)
      #set text(size: 10pt, fill: luma(90))
      #(
        (
          if doc-id != none { [ID: #doc-id] },
          if version != none { [Version: #version] },
          if status != none { [Status: #status] },
        )
          .filter(x => x != none)
          .join([ #sym.bullet ])
      )
    ]
    #document-list(documents)
  ]
]

// --- Table of contents ------------------------------------------------------
#let toc-page(title: "Contents", depth: 3) = {
  outline(title: title, depth: depth, indent: auto)
  pagebreak()
}

// --- Running header / footer -------------------------------------------------
#let page-header(title: none, date: none) = {
  set text(size: 9pt, fill: luma(90))
  grid(columns: (1fr, auto), align: (left, right), [#title], [#date])
  line(length: 100%, stroke: 0.5pt + luma(160))
}

#let page-footer() = {
  set text(size: 9pt, fill: luma(90))
  align(center, context counter(page).display("1"))
}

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
  show-toc: true,
  toc-depth: 3,
  ..rest,
  doc,
) = {
  let date = if date == none { datetime.today().display("[year]-[month]-[day]") } else { date }
  let sans = as-array(font-sans)
  let serif = as-array(font-serif)
  let mono = as-array(font-mono) + sans

  // Document metadata.
  set document(title: title, author: author-names(author))

  // Page: body pages get the running header and the page number.
  set page(
    paper: paper,
    margin: (x: 2.2cm, top: 2.8cm, bottom: 2.5cm),
    header: page-header(title: title, date: date),
    footer: page-footer(),
  )

  // Text and paragraphs.
  set text(lang: lang, font: sans, size: 10.5pt)
  set par(justify: true, leading: 0.75em, spacing: 1em)

  // Headings.
  set heading(numbering: "1.1")
  show heading: set text(font: sans, weight: "bold")
  show heading: set block(above: 1.4em, below: 0.8em)
  show heading.where(level: 1): set text(size: 18pt)
  show heading.where(level: 2): set text(size: 14pt)
  show heading.where(level: 3): set text(size: 12pt)

  // Code, links, tables.
  show raw: set text(font: mono, size: 0.9em)
  show raw.where(block: true): block.with(width: 100%, fill: luma(245), inset: 8pt, radius: 3pt)
  show link: set text(fill: style-color(style, "accent-color", accent-color))
  set table(
    stroke: 0.5pt + luma(170),
    inset: 6pt,
    fill: if has-table-style(style) {
      (_, row) => if row == 0 { style-color(style, "table-header-fill", table-header-fill) } else if calc.even(row) { style-color(style, "table-stripe-fill", table-stripe-fill) } else { none }
    } else { none },
  )

  // Front matter.
  if show-cover {
    cover-page(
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
    )
    counter(page).update(1)
  }
  if show-toc {
    toc-page(title: if lang == "ja" { "目次" } else { "Contents" }, depth: toc-depth)
  }
  front-extras(
    lang: lang,
    style: style,
    features: features,
    applications: applications,
    abstract-text: abstract-text,
    index-terms: index-terms,
    approvers: approvers,
    revision-history: revision-history,
  )

  doc
  bibliography-section(bibliography, lang)
}
