// ============================================================================
// markdown-to-typst PDF template: report.typ  (reports)
//
// Written by markdown-to-typst into the template directory; never overwritten
// once it exists. Differences from default.typ: serif body text, an organization
// line and the logo on the cover, the document id in the running header,
// striped tables, "Fig. N" figure captions, and every top-level heading starts
// a new page.
//
// The table of contents, footer and the shared components (author block,
// front extras, logo, bibliography) are imported from default.typ, so editing
// those there changes every template. To give the report its own, define a
// function of the same name below instead of importing it.
// ============================================================================

#import "default.typ": (
  accent-color, as-array, author-block, author-names, bibliography-section, default-font-mono, default-font-sans,
  default-font-serif, front-extras, logo-image, page-footer, style-color, table-header-fill, table-stripe-fill,
  toc-page,
)

// Running header: title on the left, document id and date on the right.
#let report-header(title: none, date: none, doc-id: none) = {
  set text(size: 9pt, fill: luma(90))
  grid(
    columns: (1fr, auto),
    align: (left, right),
    [#title],
    [#if doc-id != none [#doc-id #sym.bullet ]#date],
  )
  line(length: 100%, stroke: 0.5pt + luma(160))
}

// "Fig. 3. caption": bold label and number, italic text.
#let figure-caption(supplement, number, body) = [
  #strong[#supplement #number]. #emph(body)
]

// The bundle cover's numbered document list. Defined here, not imported from
// default.typ, so this template still compiles beside an older default.typ.
#let document-list(documents) = if documents != none and documents.len() > 0 {
  v(2.5em)
  set text(size: 10.5pt)
  align(center, stack(dir: ttb, spacing: 0.6em, ..documents.enumerate().map(((i, d)) => [#(i + 1). #d])))
}

#let report-cover(
  title: none,
  subtitle: none,
  author: none,
  date: none,
  organization: none,
  doc-id: none,
  version: none,
  status: none,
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
    #line(length: 60%, stroke: 1pt)
    #v(1em)
    #text(size: 26pt, weight: "bold")[#title]
    #if subtitle != none [
      #v(0.8em)
      #text(size: 14pt)[#subtitle]
    ]
    #v(1em)
    #line(length: 60%, stroke: 1pt)
    #v(3em)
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

#let conf(
  title: "Untitled",
  subtitle: none,
  author: none,
  date: none,
  organization: none,
  doc-id: none,
  version: none,
  status: none,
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

  set document(title: title, author: author-names(author))

  set page(
    paper: paper,
    margin: (x: 2.4cm, top: 3cm, bottom: 2.6cm),
    header: report-header(title: title, date: date, doc-id: doc-id),
    footer: page-footer(),
  )

  // Body text is serif; headings stay sans.
  set text(lang: lang, font: serif, size: 10.5pt)
  set par(justify: true, leading: 0.85em, spacing: 1.1em)

  set heading(numbering: "1.1")
  show heading: set text(font: sans, weight: "bold")
  show heading: set block(above: 1.5em, below: 0.9em)
  show heading.where(level: 1): set text(size: 20pt)
  show heading.where(level: 2): set text(size: 15pt)
  show heading.where(level: 3): set text(size: 12pt)
  show heading.where(level: 1): it => {
    pagebreak(weak: true)
    it
  }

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

  show figure.where(kind: image): set figure(supplement: "Fig.")
  show figure.caption: it => figure-caption(it.supplement, context it.counter.display(it.numbering), it.body)

  if show-cover {
    report-cover(
      title: title,
      subtitle: subtitle,
      author: author,
      date: date,
      organization: organization,
      doc-id: doc-id,
      version: version,
      status: status,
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
