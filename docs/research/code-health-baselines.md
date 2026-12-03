# Code health, regression gates and dependency evidence — research record (2026-12-04)

Observed on 2026-12-04. This is a follow-up to
[History analysis, architecture conformance and graph rendering](visualization-history-conformance.md),
[Structural diff and identity](structural-diff-identity.md), and
[Code graph tools in the AI era](ai-era-code-graph-tools.md). It records the
additional findings from product documentation, source code, and published
studies. No tools were run against a codebase for this report.

## Which regressions a gate sees

**Stored violations.** dependency-cruiser's `--baseline` writes the known
violations to `.dependency-cruiser-known-violations.json` by default.
`--ignore-known` treats matching findings as ignored. When updating a
baseline, `--baseline-mode shrink-only` can remove resolved entries while
preventing new ones from being accepted into it.
https://github.com/sverweij/dependency-cruiser/blob/main/doc/cli.md

ArchUnit's `FreezingArchRule` records existing violations in a
`ViolationStore` and reports new ones on later runs. Fixing a violation
shrinks the store. The default text matcher ignores source line numbers,
so a line shift alone does not count as a new violation. The default store
uses plain text files.
https://www.archunit.org/userguide/html/000_Index.html#_freezing_arch_rules

ESLint's bulk suppressions store an allowance by file and rule, with a
count of violations. The allowance is therefore a count at that
granularity. `--prune-suppressions` reduces or removes stale allowances.
ESLint normally reports prunable suppressions as an error.
https://eslint.org/docs/latest/use/suppressions

**Comparison with a prior analysis.** An NDepend quality gate can query
findings or metrics against its analysis baseline. Its documentation shows
a gate on growth in technical debt. A failing gate gives its console
runner a nonzero exit status. Sonargraph (documented since 10.3, with a
commercial licence) defines conditions on both the current system and its
diff against a baseline. One example requires a reduction in architecture
violations.
https://www.ndepend.com/docs/quality-gates
https://eclipse.hello2morrow.com/doc/standalone/content/defining_qualitygates.html

**New code or changed lines.** golangci-lint's `--new-from-rev` filters
reported issues using the Git diff. By default an issue must be on a
changed line, so an issue anchored elsewhere in the same file can be
filtered out. `--whole-files` widens the filter to modified files.
https://golangci-lint.run/docs/welcome/faq/
https://golangci-lint.run/docs/configuration/file/

The default SonarQube Cloud *Sonar way* gate applies to new code. It
requires A ratings for reliability, security and maintainability, review
of all new security hotspots, at least 80% test coverage and at most 3%
duplication. Cloud ignores the coverage and duplication conditions for
fewer than 20 new lines.
https://docs.sonarsource.com/sonarqube-cloud/standards/managing-quality-gates/introduction-to-quality-gates

## Dependency units and architecture features

A module edge and a use of a particular definition count different
things. dependency-cruiser and Madge build file or module dependency
graphs. The Go language specification prohibits cyclic package imports.
ArchUnit's imported Java bytecode model exposes particular method calls,
constructor calls and field accesses. NDepend's .NET code model can
inspect methods and fields used by a method. Go's `deadcode` uses rapid
type analysis on a program's reachable functions and call sites. Its
graph answers a reachability question. The prior history and conformance
report already covers the module graph exposed by cargo-modules.
https://github.com/sverweij/dependency-cruiser/blob/main/doc/rules-reference.md
https://github.com/pahen/madge
https://go.dev/ref/spec#Import_declarations
https://www.archunit.org/userguide/html/000_Index.html
https://www.ndepend.com/aPi/NDepend.CodeModel.IMethod.html
https://go.dev/blog/deadcode

Martin's afferent coupling (`Ca`) counts incoming dependencies, efferent
coupling (`Ce`) counts outgoing dependencies, and instability is
`Ce / (Ca + Ce)` when the denominator is positive. The tool's unit matters.
dependency-cruiser's folder report counts external modules on the
incoming and outgoing sides. ArchUnit reports the metrics for configured
components of classes. NDepend reports assembly coupling by counting
types outside the assembly and defines separate coupling metrics at
namespace, type and member levels.
https://github.com/sverweij/dependency-cruiser/blob/main/doc/cli.md
https://www.archunit.org/userguide/html/000_Index.html#_component_dependency_metrics_by_robert_c_martin
https://www.ndepend.com/docs/code-metrics

Sonar announced its acquisition of Structure101 on 2024-10-15 and later
described building design and architecture capabilities into SonarQube
Cloud. Cloud's architecture documentation describes comparing the observed
architecture with intended dependencies and raising findings through the
quality gate workflow. Its architecture language list, observed for this
report, contains C#, Java, JavaScript, Python and TypeScript. The list is
specific to architecture analysis.
https://www.sonarsource.com/company/press-releases/sonar-acquires-structure101-to-strengthen-code-quality-offering/
https://community.sonarsource.com/t/structure101-in-sonarcloud/147702
https://docs.sonarsource.com/sonarqube-cloud/architecture-analysis

The backend can also differ across products that display a similarly
named metric. For Go, Rust and TypeScript, Codacy's supported-tools table
names Lizard as its complexity analyzer.
https://docs.codacy.com/getting-started/supported-languages-and-tools/

## What published studies measured

- Shepperd (1988) reviewed the evidence for cyclomatic complexity as an
  engineering predictor and argued that, for a broad class of software,
  it often acts as a proxy for lines of code. The author's uploaded text
  was accessible.
  Unverified: The DOI route was unavailable. https://doi.org/10.1049/sej.1988.0003
  https://www.researchgate.net/publication/3407068_A_Critique_of_Cyclomatic_Complexity_as_a_Software_Metric
- Jay et al. (2009) reported a strong linear relationship between lines
  of code and cyclomatic complexity in the projects they measured.
  Landman et al. (2016) reported moderate correlation for individual Java
  methods and C functions and stronger correlation after aggregation.
  The university-hosted author manuscript and the corrigendum were
  opened. The corrigendum says the corrections leave the conclusions intact.
  https://doi.org/10.4236/jsea.2009.23020
  https://file.scirp.org/pdf/JSEA20090300001_74742661.pdf
  Unverified: The Landman publisher page was inaccessible. https://doi.org/10.1002/smr.1760
  https://pure.tue.nl/ws/portalfiles/portal/10167317/Landman2015_ccsloc_jsep2015_preprint_2_.pdf
  https://ir.cwi.nl/pub/27002/JOSW1115.pdf
- El Emam et al. (2001) studied class fault-proneness in a C++
  telecommunications framework. The tested object-oriented metrics lost
  their association with field faults after controlling for class size in
  that system. The authors' report was accessible through its uploaded
  copy.
  Unverified: The DOI resolved to the IEEE record without the full text. https://doi.org/10.1109/32.935855
  https://www.researchgate.net/publication/3188171_The_confounding_effect_of_class_size_on_the_validity_of_object-oriented_metrics
- Muñoz Barón et al. (2020) found positive associations between cognitive
  complexity and comprehension time and subjective ratings. Associations
  with the correctness of comprehension tasks were mixed. Lavazza et al.
  (2023) reported comparable associations for cognitive complexity and
  traditional measures such as lines of code and cyclomatic complexity,
  with little added predictive accuracy in their models. The accessible
  copy and abstract support the latter result.
  https://arxiv.org/abs/2007.12520
  Unverified: The Lavazza publisher page was inaccessible. https://doi.org/10.1016/j.jss.2022.111561
  https://www.researchgate.net/publication/365596221_An_empirical_evaluation_of_the_Cognitive_Complexity_measure_as_a_predictor_of_code_understandability
- Nagappan and Ball (2005) reported that churn measures relative to
  component size and time predicted defect density in a Windows Server
  2003 case study. This was a prediction from change history. Tornhill
  and Borg's *Code Red* relates a vendor code-health score to observed
  defects and work on commercial code. Its reported effect sizes are
  already in the history and conformance record.
  Unverified: The Nagappan and Ball publisher page was inaccessible. https://doi.org/10.1145/1062455.1062514
  https://www.microsoft.com/en-us/research/publication/use-of-relative-code-churn-measures-to-predict-system-defect-density/
  https://arxiv.org/abs/2203.04374

## Macro expansion, generated code and missing evidence

The Rust cyclomatic counter in rust-code-analysis visits the parsed
source's syntax nodes. Its Rust visitor has no case that expands a macro
invocation. For Clippy, an issue report
demonstrates a function with thirteen `tracing::info!` invocations
receiving a cognitive-complexity score of 27, and attributes the result to
expansion. This is a reported reproduction for that lint and example.
https://raw.githubusercontent.com/mozilla/rust-code-analysis/master/src/metrics/cyclomatic.rs
https://github.com/rust-lang/rust-clippy/issues/7905

golangci-lint documents strict generated-file markers, a more permissive
setting, and a setting that disables generated-file exclusion.
SonarQube Server 10.3 documents a C# analyzer setting for including
tool-generated files, which it skips by default. These are explicit
choices about report scope.
https://golangci-lint.run/docs/configuration/file/
https://docs.sonarsource.com/sonarqube-server/10.3/analyzing-source-code/languages/csharp

Some tools expose particular gaps. dependency-cruiser's
`couldNotResolve` condition lets a rule report unresolved module
dependencies. SonarQube Server documents project-level analysis
warnings. Evidence coverage of an individual reported complexity value
is a narrower question. In this review of published documentation and
source, no example was found of a complexity result paired with source
ranges identifying branches that its analyzer did not inspect. This
observation is limited to the material reviewed here.
https://github.com/sverweij/dependency-cruiser/blob/main/doc/rules-reference.md
https://docs.sonarsource.com/sonarqube-server/2025.5/analyzing-source-code/troubleshooting-the-analysis
