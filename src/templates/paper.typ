// ============================================================================
// markdown-to-typst PDF template: paper.typ  (conference / journal papers)
//
// Written by markdown-to-typst into the template directory; never overwritten
// once it exists. Modelled on IEEE two-column papers: the title, authors,
// abstract and index terms span both columns at the top of the first page,
// the body is two serif columns with a 12pt gutter, tables and figures are
// captioned "TABLE I" / "Fig. 1".
//
// With `lang: "en"` the headings follow IEEE style (centred, upper-case Roman
// numerals "I.", italic "A." sub-headings). Any other language keeps ordinary
// numbered headings and Japanese labels, which suits CJK text better.
//
// `show-cover: false` leaves the title block out. Front matter keys a paper
// has no natural place for (features, applications, revision history,
// approvers) are listed after the bibliography. For references either set the
// `bibliography` key or write `#bibliography("refs.bib")` in a typst block.
//
// Shared components (author list, features list, tables, ...) are imported
// from default.typ, so editing them there changes every template.
// ============================================================================

#import "default.typ": (
  accent-color, approval-table, as-array, author-block, author-names, bibliography-section, default-font-mono,
  default-font-sans, default-font-serif, features-list, logo-image, page-footer, page-header, param-table-style,
  pick-label, revision-history-table, style-color, toc-page, typst-bibliography,
)

// --- Customize these ---------------------------------------------------------
#let body-size = 10pt
#let column-gutter = 12pt
// English papers try these Latin faces first (italics, Times-like colour);
// Japanese glyphs still come from `font-serif`.
#let latin-serif = ("Libertinus Serif", "Times New Roman", "Liberation Serif")
#let page-margin = (x: 1.7cm, top: 2.2cm, bottom: 2.4cm)

// The bundle cover's numbered document list. Defined here, not imported from
// default.typ, so this template still compiles beside an older default.typ.
#let document-list(documents) = if documents != none and documents.len() > 0 {
  v(0.8em)
  set text(size: 9pt)
  stack(dir: ttb, spacing: 0.4em, ..documents.enumerate().map(((i, d)) => [#(i + 1). #d]))
}

#let present(x) = x != none and x.len() > 0

// "I." for level 1, "A." for level 2, "1)" for level 3, "a)" below.
#let ieee-numbering(..nums) = {
  let n = nums.pos()
  if n.len() == 1 {
    numbering("I.", n.first())
  } else if n.len() == 2 {
    numbering("A.", n.last())
  } else if n.len() == 3 {
    numbering("1)", n.last())
  } else {
    numbering("a)", n.last())
  }
}

#let ieee-headings(body) = {
  set heading(numbering: ieee-numbering)
  show heading: set block(above: 1.1em, below: 0.6em)
  show heading.where(level: 1): it => {
    set align(center)
    set text(size: body-size, weight: "regular")
    block(above: 1.3em, below: 0.7em, upper[#if it.numbering != none [#context counter(heading).display(it.numbering) ]#it.body])
  }
  show heading.where(level: 2): set text(size: body-size, weight: "regular", style: "italic")
  show heading.where(level: 3): set text(size: body-size, weight: "regular", style: "italic")
  body
}

#let plain-headings(sans, body) = {
  set heading(numbering: "1.1")
  show heading: set text(font: sans, weight: "bold", size: body-size)
  show heading: set block(above: 1.2em, below: 0.6em)
  show heading.where(level: 1): set text(size: 11.5pt)
  body
}

// --- Title block -------------------------------------------------------------
#let paper-title-block(
  title: none,
  subtitle: none,
  author: none,
  date: none,
  doc-id: none,
  version: none,
  status: none,
  organization: none,
  documents: none,
  abstract-text: none,
  index-terms: none,
  logo: none,
  lang: "ja",
) = {
  let info = (organization, doc-id, version, status, date).filter(x => x != none)
  place(top + center, scope: "parent", float: true, clearance: 1.4em, block(width: 100%)[
    #align(center)[
      #if logo != none [
        #logo-image(logo, height: 1.2cm)
        #v(0.6em)
      ]
      #text(size: 18pt, weight: "bold")[#title]
      #if subtitle != none [
        #v(0.4em)
        #text(size: 12pt)[#subtitle]
      ]
      #if author != none [
        #v(1em)
        #author-block(author)
      ]
      #if info.len() > 0 [
        #v(0.8em)
        #text(size: 9pt, style: "italic")[#info.join([ #sym.bullet ])]
      ]
      #document-list(documents)
    ]
    #if abstract-text != none and abstract-text != "" [
      #v(1.2em)
      #set par(first-line-indent: 0pt)
      #text(size: 9pt, style: "italic")[#strong(pick-label(lang, "概要", "Abstract")) — #abstract-text]
    ]
    #if present(index-terms) [
      #v(0.6em)
      #set par(first-line-indent: 0pt)
      #text(size: 9pt, style: "italic")[#strong(pick-label(lang, "キーワード", "Index Terms")) — #index-terms.join(", ")]
    ]
  ])
}

#let has-auto-column(columns) = if type(columns) == array { columns.any(c => c == auto) } else { columns == auto }

// A table with every `auto` column replaced by `1fr`, so it fills the column.
#let stretch-columns(t) = {
  let fields = t.fields()
  let children = fields.remove("children")
  let columns = fields.columns
  fields.insert("columns", if type(columns) == int { columns * (1fr,) } else if type(columns) == array { columns.map(c => if c == auto { 1fr } else { c }) } else { (1fr,) })
  table(..fields, ..children)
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
  show-toc: false,
  toc-depth: 3,
  ..rest,
  doc,
) = {
  let date = if date == none { datetime.today().display("[year]-[month]-[day]") } else { date }
  let sans = as-array(font-sans)
  let english = lang == "en"
  let serif = if english { latin-serif + as-array(font-serif) } else { as-array(font-serif) }
  let mono = as-array(font-mono) + sans

  set document(title: title, author: author-names(author))

  set page(
    paper: paper,
    margin: page-margin,
    columns: 2,
    header: context if counter(page).get().first() > 1 { page-header(title: title, date: date) },
    footer: page-footer(),
  )
  set columns(gutter: column-gutter)

  set text(lang: lang, font: serif, size: body-size)
  set par(justify: true, leading: 0.55em, spacing: 0.6em, first-line-indent: 1em)

  show: body => if english { ieee-headings(body) } else { plain-headings(sans, body) }

  show raw: set text(font: mono, size: 0.9em)
  show raw.where(block: true): block.with(width: 100%, fill: luma(245), inset: 6pt, radius: 2pt)
  show link: set text(fill: style-color(style, "accent-color", accent-color))

  // Figures read "Fig. 1" and tables "TABLE I" (captioned above); other
  // languages use their own words and plain numbers.
  set figure(gap: 0.7em)
  show figure.where(kind: image): set figure(supplement: if english { [Fig.] } else { [図] })
  show figure.where(kind: table): set figure(
    supplement: if english { [TABLE] } else { [表] },
    numbering: if english { "I" } else { "1" },
  )
  show figure.where(kind: table): set figure.caption(position: top)
  show figure.caption: set text(size: 8pt)
  set figure.caption(separator: if english { [. ] } else { [ ] })
  show figure.where(kind: image): set image(width: 100%)

  set table(..param-table-style(style: style), inset: 3.5pt)
  show table: set text(size: 8pt, hyphenate: false)
  show table: set par(justify: false)
  show table: it => if has-auto-column(it.columns) { stretch-columns(it) } else { it }

  set typst-bibliography(style: "ieee")
  show typst-bibliography: set text(size: 8pt)

  if show-cover {
    paper-title-block(
      title: title,
      subtitle: subtitle,
      author: author,
      date: date,
      doc-id: doc-id,
      version: version,
      status: status,
      organization: organization,
      documents: documents,
      abstract-text: abstract-text,
      index-terms: index-terms,
      logo: logo,
      lang: lang,
    )
  }
  if show-toc {
    toc-page(title: pick-label(lang, "目次", "Contents"), depth: toc-depth)
  }

  doc
  bibliography-section(bibliography, lang)

  features-list(features, title: pick-label(lang, "特長", "Features"))
  features-list(applications, title: pick-label(lang, "用途", "Applications"))
  revision-history-table(revision-history, lang: lang, style: style)
  approval-table(approvers, lang: lang, style: style)
}
