# @bpmnkit/core

## 1.19.0

### Minor Changes

- 5f1d59a: SVG export and the canvas share one check for diagram colours, exported as `isPlainColor`.

### Patch Changes

- 5f1d59a: `optimize()` and `parseProcessText()` take linear time on long condition and title text. A condition list without commas between its items, such as `=[1 2]`, is no longer reported as a literal condition.
- 5f1d59a: Long and unusual documents read, validate, lay out and diff in near-linear time. FEEL: context entries and names are own entries only (`toString` works as a key), and nested filters, far-apart exponents and distinct values of long lists are fast. SVG export takes only plain colours from the diagram. Markdown docs and generated types escape names fully. Engine: decision ids and variable names match as text. Profiles: any name is safe to store, and the invalid-store error no longer quotes the file.
- 5f1d59a: Limits far above real processes. Engine: `maxCallDepth` (default 1,000) and `maxLoopInstances` (default 100,000) in `EngineOptions`; an instance past them fails with an error that names the limit. FEEL: `for`/`some`/`every` values that lead to no combination count towards the iteration limit, and numbers with an exponent beyond ±13,000 print in short form. Process text: at most 10,000 flows are drawn in place of flows into boundary events.
- 5f1d59a: Limits and stricter output in the Rust crates. XML nests at most 128 levels, FEEL expressions 256 and DMN requirement chains 256; deeper documents are errors instead of ending the process. Long documents are read, checked and laid out in near-linear time. DI colours must be plain colours, ASCII output drops terminal control characters, and generated Rust and Java keep document text inside comments and strings. reebe: gRPC needs the same credentials as REST, a config file that does not parse stops the start, and extreme values no longer end the engine. Desktop: a content security policy, and the AI server stops with the app. Process text: `lane` and `msg` lines written before their nodes resolve to them.
- 5f1d59a: Second hardening pass. FEEL: one evaluation does at most 10,000,000 steps across its loops, filters and function calls, and is `null` past that (TypeScript and Rust); the TypeScript evaluator also bounds value size, nesting and string length, and its regex functions use a linear-time matcher for costly patterns. Engine: an exception while an element runs fails the instance. Proxy: custom headers are not forwarded to another origin on a redirect, request bodies stop at 16 MiB, file watchers stop with their trigger. reebe: OIDC tokens need the configured audience, unknown `[auth]` keys stop the start, cancelling an instance ends the instances it called. Connector runtime: a redirect to another origin fails a request that carries credentials.
- Updated dependencies [5f1d59a]
- Updated dependencies [5f1d59a]
- Updated dependencies [5f1d59a]
  - @bpmnkit/feel@2.1.2

## 1.18.4

### Patch Changes

- 462a0f0: Lint `data-flow` no longer warns on connector tasks: static input values (`GET`, `noAuth`) are not read as undefined variables, and variables set by `resultExpression` or a script's `resultVariable` count as set.
- Updated dependencies [b8999e6]
- Updated dependencies [d323491]
- Updated dependencies [8711af9]
- Updated dependencies [deea32f]
  - @bpmnkit/feel@2.1.1

## 1.18.3

### Patch Changes

- 5639dcd: Adapt to `@bpmnkit/feel` numbers being Decimal128 `FeelNumber`s (#320). The engine evaluates exactly inside a FEEL expression, so a gateway condition such as `= amount * 1.1 <= 110` with `amount = 100` takes the conditional flow, as on Camunda 8, and `0.1 + 0.2 = 0.3` is `true`. Process and DMN variables, DMN decision results and `feel:evaluated` event results stay plain JSON-like data: numbers are converted with `toJs` (a variable set from `0.1 + 0.2` is the JS number `0.3`). DMN `COLLECT` aggregations (`SUM`, `MIN`, `MAX`, `COUNT`) now add and compare exactly. The FEEL playground shows a number result with its scale (`100 * 1.1` is `110.0`), and the Zeebe validator recognises FEEL numbers when reporting a result type.
- Updated dependencies [5639dcd]
  - @bpmnkit/feel@2.0.0

## 1.18.2

### Patch Changes

- b784a61: Auto-layout: boundary handlers stay straight under their hosts and a gateway branch that would cross their row goes above the spine; loops stay inside their pool; `placeNewShapes` keeps a loop back off another flow's port and puts a boundary event's name beside its outgoing flow.
- b784a61: Auto-layout: a message flow crosses an expanded sub-process's frame like a pool's, missing only the shapes inside, instead of going round the whole pool stack.

## 1.18.1

### Patch Changes

- b638979: Messages, help text and hints name the `bpmnkit` command instead of `casen` (still an alias).

## 1.18.0

### Minor Changes

- 2a2a5cd: `FormBuilder` and `GroupBuilder` gain fluent methods for every form-js component type: `number`, `datetime`, `taglist`, `button`, `dynamiclist`, `iframe`, `image`, `table`, `html`, `separator`, `spacer`, `expression`, `filepicker`, `documentPreview`.

## 1.17.0

### Minor Changes

- 2130e32: Auto-layout composes cleaner diagrams: one frame for all pools, crossing-aware pool order, stacked message tracks, a 10 px grid phase, artifacts under their task, an exception row for boundary handlers, shared columns for detours, and compacted lanes. New opt-in `engine: "layered"` (Sugiyama-style) next to the default `semantic` engine. `pnpm layout:score` scores layouts against a ratchet baseline.

## 1.16.0

### Minor Changes

- 3582cc4: Lanes, pools and message flows can be written. `ProcessBuilder.lane()` and `.participant()`, `DiagramBuilder.withAutoLayout()`; the compact format's `lanes`, `executable`, `participants` and `messageFlows` keys (`CompactLane`, `CompactParticipant`, `CompactMessageFlow`), which `reconcileCompact` checks; `lane`, `pool` and `msg` lines in process text, written by `writeProcessText` and read by `parseProcessText` and `parseProcessDelta` (with `- msg`); a `pool` line needs its bracket (`pool id[Name]`, or `pool id[]` for no name), and `lane id[]: …` is an unnamed lane, so an unnamed lane or pool reads back unnamed. Auto-layout insets nested lanes and draws the lanes of a pool with no nodes yet. New helpers: `allLanes`, `leafLanes`, `laneOf`, `assignLane`, `laneForNewNode`, `laneProblems`, `collaborationProblems`, `messageEndProblem`, `primaryProcess`, `pinPrimaryProcess`, `nameFromId`, `writableMessageLabel`, `POOL_LINE`, `MESSAGE_LINE`. `BpmnDefinitions.primaryProcessId` is written as `bpmnkit:primaryProcess` on `<definitions>` only when the file alone would lead `primaryProcess` to another process. Continuing a laned document puts a new node in its predecessor's lane; `DiagramBuilder` keeps a child process's pool and refuses a collaboration in which a process with content has no participant, or in which an id is used twice anywhere in the document (two processes declaring the same lane included). A boundary event stays in its host's lane: `assignLane` refuses to move it elsewhere and `laneProblems` reports one that is.

### Patch Changes

- 3582cc4: Reading Flowable Modeler files: a `<definitions>` without an `id` (the schema makes it optional, and the Flowable Modeler omits it) now parses, with `id: ""`, and is written back without one; it used to throw `ParseError`. `isExecutable` is read as an `xsd:boolean`, so `1`/`0` and surrounding whitespace count, and a value that is not a boolean is dropped rather than read as `false`. Nested lanes saved by earlier versions inside a `<laneSet>` (instead of `<childLaneSet>`) are read back instead of lost. `semanticHash` moves only for files that use those spellings or legacy nested lane sets, which previously lost the value or the lanes.
- Updated dependencies [65901c8]
  - @bpmnkit/feel@1.1.3

## 1.15.0

### Minor Changes

- e7f0bc0: Builder fixes for coding agents: nested `branch()` inside sub-processes no longer drops elements; an empty branch throws; message-flow endpoint errors suggest close ids; `branch(name)` no longer labels parallel/event-based gateway flows; `correlationKey` on message end/throw events; `DiagramBuilder.message()` merges into an existing message; a 2nd incoming flow into a task gets an exclusive `<id>_merge` gateway; edits give new event definitions ids; `placeNewShapes` reports overlapping new shapes; `dataObjectReference` declares its data object; data associations get ids and DI edges; root `bpmn:dataStore`; lint skips data elements in `flow/unreachable`/`flow/dead-end`; `DiagramBuilder.build()` reports ids reused across pools. BPMN agent card: path decision rule, compact example, one gate, stop rule.
- e7f0bc0: `ProcessBuilder.inLane(id, { name })` and a per-node `lane` option build lanes (`laneSet`) without raw XML; auto-layout draws the bands. A process that uses lanes needs every top-level flow node in one.
- e7f0bc0: `casen build <spec>`: a text spec (pools, lanes, message flows, data), CompactDiagram JSON or a builder module becomes a laid-out `.bpmn` plus a form per user task, linted like c8ctl (each finding names its `.bpmnlintrc` key) and, with `--deploy`, deployed with its forms (env credentials like c8ctl). `--edit` changes an existing file and keeps its layout. casen no longer prints Node process warnings. Core: `attachUserTaskForms`, `parseFormFields`, `makeRoom`; data references stay in their task's lane, `bpmn:dataObject` gets no shape, and data elements need no lane in the builder.
- e7f0bc0: Line format: `decision=<id>` on rule tasks, else the decision id is the name kebab-cased. `expand` writes `xsi:type="bpmn:tFormalExpression"` on conditions. Layout: black-box pools prefer the stack's edges, message flows get labels in the band between pools, event names move off a docking message flow. `casen build`: message throws keep `messageRef` (keyed like the process's catches), one `bpmn:dataStore` per name across pools, a plain start a message flow reaches becomes a message start.

### Patch Changes

- e7f0bc0: The published agent docs now say it themselves: `AGENTS.md` and the BPMN card tell an agent to read them once, that the card is self-sufficient (`casen build`: spec to lint-clean `.bpmn` and forms in one command) and not to search `dist/*.d.ts`; `casen agent-card <bpmn|dmn|form>` prints the same cards.

## 1.14.0

### Minor Changes

- 086acf7: New `@bpmnkit/core/svg` entry: `exportSvg` without auto-layout or label-style reading bundled in (pass `layout` / `labelStyles` to opt in). The main export is unchanged.
- 19c5bd0: `@bpmnkit/viewer-lite` is light by default instead of following `prefers-color-scheme` (a dark OS no longer gives a dark, bluish diagram on a light page). `theme: "auto"` opts back in, `theme` also takes a partial `SvgThemeColors` palette, and `--bpmnkit-viewer-*` CSS variables or `data-theme` on the script brand it without code. `toHtml` gets `theme` and `colors` options (values are validated). `casen export html` gets `--theme light|dark|auto` and a repeatable `--color key=value`. `@bpmnkit/core/svg` exports `SVG_THEMES`.

## 1.13.0

### Minor Changes

- 4d89511: Add `diffBpmn(before, after)`: a semantic diff of two models with field-level changes, layout-only moves, per-plane counts and a semantic hash of each side.
- 4d89511: `exportSvg` gains `scale`, `maxSize`, `colors: "di"`, `plane`, `autoLayout`, `font`, `elementIds`, `background` and custom theme colours; new `exportSvgDetailed`, `exportDrdSvg` and `exportDecisionTableSvg`. Data objects/stores, groups and multi-instance, compensation and call-activity markers are now drawn.

## 1.12.0

### Minor Changes

- e6dd639: Add `diffBpmn(before, after)`: a semantic diff of two models with field-level changes, layout-only moves, per-plane counts and a semantic hash of each side.
- e6dd639: Add `renderDiffHtml(before, after, diff, options)`, a self-contained HTML diff viewer (both diagrams with highlighted changes, side by side or overlaid, change list, no network), and `diffToSvg(after, diff)`, the later diagram with the changes drawn over it. `casen diff bpmn` gets `--html <file>` and `--png <file>`.
- e6dd639: `exportSvg` gains `scale`, `maxSize`, `colors: "di"`, `plane`, `autoLayout`, `font`, `elementIds`, `background` and custom theme colours; new `exportSvgDetailed`, `exportDrdSvg` and `exportDecisionTableSvg`. Data objects/stores, groups and multi-instance, compensation and call-activity markers are now drawn.

## 1.11.0

### Minor Changes

- d7fb215: core: add `placeNewShapes()` to draw only elements without shapes. cli: `generate bpmn --input --patch` keeps the existing layout.

## 1.10.1

### Patch Changes

- 293b8bb: Refresh the bundled Camunda connector templates and add the `managed-script` alias for `io.camunda.connectors.ManagedScript.v1`.

## 1.10.0

### Minor Changes

- e57db77: Deployability gate. `assertDeployable(definitions, { camundaVersion?, resolver?, limits?, placeholders? })` checks the serialized model with `validateDeployableXml` and returns `{ definitions, placeholders, warnings }`, or throws a `DeployabilityError` (code `"deployability-error"`, with `findings` and `camundaVersion`) whose message lists every error: `Not deployable on Camunda <version>: <n> error(s)` and one `- <elementId>: <message> (zeebe/<rule>)` line each. With `placeholders: true` it fills missing job types, message names, correlation keys, signal names, error and escalation codes, timers, called process ids, decision ids and gateway conditions on a copy (the values are in `PLACEHOLDERS`, each fill is reported) and checks again; the input is never mutated.

  Behaviour change: `Bpmn.export(definitions, { validate })` now defaults to `"auto"`, which throws a `DeployabilityError` when the model targets Camunda 8 (`modeler:executionPlatform="Camunda Cloud"`, checked for its `executionPlatformVersion`) and Zeebe would reject it. Models for other platforms are not checked. `"error"` checks any model, `"warn"` logs the message instead of throwing, and `validate: false` restores the old behaviour, for example for a work-in-progress diagram. `"warn"` and `"error"` now use the Zeebe validator instead of `lintDiagram`, and `"error"` throws `DeployabilityError` instead of `ValidationError`.

  Builder gate. `ProcessBuilder.build()` and `DiagramBuilder.build()` take `validate` (default `true`), `placeholders` and `camundaVersion` (`BuildGateOptions`). A model that targets Camunda 8 (every new one) is checked: first the builder's rules, which throw a plain `Error` naming the element and the fix, then `assertDeployable`, which throws its `DeployabilityError`; `placeholders: true` returns the filled model. The rules: every branch of an exclusive or inclusive gateway with several outgoing flows needs `.condition()` or `.defaultFlow()`; a send task, message throw event or message end event needs the new `taskType` option (`SendTaskOptions`, `IntermediateThrowEventOptions`, `EndEventOptions`), written as `zeebe:taskDefinition`; an AI-agent ad-hoc sub-process refuses `activeElementsCollection`, `completionCondition` and `cancelRemainingInstances: false`, and `outputCollection`/`outputElement` come together; static correlation keys, multi-instance collections and `activeElementsCollection` are refused with the `=` form. Chaining a node after an end event now throws at the call, whatever `validate` says. Pass `build({ validate: false })` for a model that is not meant for Camunda 8 or not finished. A message shared by two pools of a `DiagramBuilder` keeps the correlation key the second pool gave it.

  Compact and process text. `expand(compact, { validate, placeholders, camundaVersion })` (`ExpandOptions`) runs `assertDeployable` by default and throws its `DeployabilityError`; its output carries `modeler:executionPlatform="Camunda Cloud"`. Pass `validate: false` for a preview or a diagram not meant for Camunda 8 (no platform is written then). `CompactElement` gains `messageName`, `correlationKey`, `signalName`, `errorCode`, `escalationCode`, `timerDate` and `timerCycle` (written as root elements and read back by `compactify`), and `interrupting: false` on an event sub-process's start event; `compactify` reads a `subProcess triggeredByEvent` as `eventSubProcess`. The line format reads and writes `msg=`, `key=`, `signal=`, `error=`, `escalation=`, `at=`, `every=` and `called=`; the id stands in for a missing message name, signal name, thrown error or escalation code, message throw job type and called process. Serializer: an event sub-process is written as `subProcess triggeredByEvent="true"`, a link event definition always has `name`, and unmodelled `ioSpecification`, data inputs/outputs and `relationship` elements are written where the BPMN schema puts them.

  Migration, connectors, plans and fixes. `convertCamunda7(definitions, { validate, placeholders, camundaVersion })` gates its result with `assertDeployable` (default on) and throws its `DeployabilityError`; `analyzeCamunda7` never gates, so it reports what a refused model leaves to do. With `placeholders: true` the fills are in `result.placeholders` and are `manual` findings of the report (construct `placeholder <field>`). `applyTemplateToElement`, `applyTemplates` and `applyConnectorLines` report the Zeebe errors of the elements they applied as problems (`kind: "not-deployable"`, `Not deployable on Camunda <version>: <id>: <message> (<rule>)`), with `validate` (default `true`) and `camundaVersion` options (`ApplyToModelOptions`). `compilePlan` and `mergePlan` take `validate`, `placeholders` and `camundaVersion`; a model Zeebe would refuse returns no `xml`, with one problem per reason, and fills are in `SynthResult.placeholders`. `mergePlan` no longer leaves stale `incoming`/`outgoing` ids, and a step the builder refuses is a problem instead of a throw. The `task/reusable-group` fix generates an executable process with its namespaces declared.

  Callers and leftovers. `assertDeployableXml(xml, { camundaVersion?, resolver?, limits? })` gates XML as it is (a file, a model's answer), with the same `DeployabilityError` message; the version defaults to the document's `executionPlatformVersion`. Serializer: documentation on `<bpmn:definitions>` (which the BPMN schema does not allow, and Zeebe refuses) is written inside a `<bpmn:extension>`, and the parser reads it back from there into `definitions.documentation`.

- d2c39e6: DMN fixes. `@bpmnkit/core`: `Dmn.export` is idempotent (kept foreign content no longer gains a blank line per export); a requirement that parsed to nothing is written without a reference instead of `href="#undefined"`; a decision's `<literalExpression>` is modelled as `DmnDecision.literalExpression` and survives next to the decision's own `<extensionElements>` (an empty `<extensionElements/>` now counts as absent); `<outputValues>` is modelled as `DmnOutput.outputValues`.

  `@bpmnkit/engine`: `evaluateDecision` throws when a UNIQUE table matches several rules; PRIORITY returns the match that ranks first in the output clause's `outputValues` and OUTPUT ORDER sorts by them (rule order without `outputValues`); a value that does not conform to its input or output `typeRef` fails the decision as in Zeebe (null, `Any` and unknown types are not checked; strings convert to temporal types). `literalExpressionText` reads `decision.literalExpression`.

- e57db77: `validateDeployable(definitions, options)` and `validateDeployableXml(xml, options)` report what Camunda 8 (Zeebe) rejects at deploy time, from `spec/zeebe-rules.json`: recursive into every sub-process, version-aware (`camundaVersion`, default the newest supported), independent of `modeler:executionPlatform`, with an optional `resolver` for the other resources of a deployment. Findings are `zeebe/<rule>` in the `deploy` category; `isDeployable(findings)` is the gate. Lint now shows them with the other engine rules. `compat/no-expression` flags an expression error or escalation code on a catch event on every version (Zeebe 8.9 still rejects it). The parser keeps `extensionElements` on a `messageEventDefinition` (`zeebe:publishMessage`). `compilePlan` gives each sub-process a start event.

### Patch Changes

- d2c39e6: BPMN model: `process.isExecutable` now keeps an explicit `isExecutable="false"` (absent, `true` and `false` are three states) instead of dropping it, and `isForCompensation` is kept on `subProcess`, `adHocSubProcess`, `transaction` and `eventSubProcess`, as it already was on tasks. The type is unchanged.
- d2c39e6: Builder fixes. `withBoundary()` refuses a host that is not an activity in all three builders (`ProcessBuilder` attached to a start or boundary event before). `build()` refuses an id used twice anywhere in the process, nested scopes included (`Duplicate element ID "<id>" in process "<processId>"`). `BranchBuilder.startEvent()` honours `isInterrupting: false`. In a branch, `connectTo()` after a nested `branch()` wires the nested branches' open ends to the target instead of a flow from `undefined`, and `textAnnotation()` there throws `textAnnotation() must follow a flow element` instead of annotating `TextAnnotation_undefined_1`. `at()` and `element()` after `insertAfter()` keep the spliced flow on what was inserted. `build()` works on a copy: the result shares no objects with the builder, building twice gives the same model, and a refused `explicitJoins` build leaves nothing behind. Continuing a document whose ids contain `→` no longer misreads a spliced flow as rewired. The `startEvent()` doc now says it chains from the current position (use `addStartEvent()` for a disconnected path).
- d2c39e6: Camunda Form parse and export are lossless: `exportForm` keeps `valuesExpression` on radio and checklist, and `validate` (now with `min`, `max`, `pattern`, `validationType`), `values` items and `layout` keep keys the model does not know in `extraProps`. `validate` of datetime and taglist is parsed into the model. An unknown component with `layout: null` or a raw `extraProps` key round-trips, and a `null` table column throws a `ParseError`.
- d2c39e6: Auto-layout draws the lanes of a process that is not inside a pool: lane shapes now sit on the process's own plane (lane header at the left edge, content moved clear of it), where before the semantic engine grouped nodes into lane bands that were never drawn. An association between two text annotations is now drawn, and an annotation linked only to another annotation is placed beside that annotation's element instead of at the fallback position.
- d2c39e6: Auto-layout fixes found while porting it to Rust: a pool whose process holds only text annotations now draws them inside the pool instead of dropping them and showing an empty 60 px pool; the orthogonal router no longer gives up on a route whose target port sits at a fractional coordinate; re-laying out a diagram whose source DI gives two elements the same id `X_di` no longer writes that id twice; an association inside a sub-process that cuts through a shape is now re-routed around it, like a top-level one. Re-laying out a model with several root processes whose source diagrams are not in process order no longer gives two diagrams the same id and plane id (which made readers that resolve DI by id, such as bpmnlint, lose one plane).
- d2c39e6: Process text fixes: `writeProcessText` writes a timer's `after=<ISO duration>` (it was dropped, so a written timer read back without its wait), and a change script reads `after=` and applies it to a new or restated timer; `feel=` on a conditional event is its condition (it was ignored with a problem); kind words are own keys, so `constructor`, `__proto__` or `toString` no longer read as a kind; `createProcessTextStream` no longer drops a boundary drawn from its host (`t > w[boundary:timer …]`) and its path from later frames and `end()`. `expand` maps a job worker's `response` to a `resultVariable` named like an `Object.prototype` member (`constructor`, `toString`).
- d2c39e6: Fixes found while porting lint, compat and migration to Rust: `convertCamunda8To7` no longer throws on a multi-instance loop that has an `id`; the compat check reads a timer date's month in UTC (a valid date was flagged west of UTC); the `task/reusable-group` fix gives the extracted process a valid BPMN id when the job type has colons; JUEL variables and task-listener events named like `Object.prototype` members (`constructor`, `toString`, ...) are no longer mistaken for known names; `dmn/invalid-type-ref` names an output with no name or id as `?` instead of `undefined`.
- e57db77: Generated BPMN deploys on more Camunda 8 models:
  - The serializer declares `xmlns:xsi` whenever `xsi:type` is written.
  - `dataAssociation(…, "input")` targets a `__targetRef_placeholder` property, as BPMN20.xsd requires.
  - `isCollection` is no longer written on a `dataObjectReference`. The builder sets it on the referenced `dataObject` instead.
  - Compact diagrams gain `linkName`, so link event names survive `compactify` and `expand`.
  - Message catches (`receiveTask`, `intermediateCatchEvent`, `boundaryEvent`, and the message start of an event sub-process) now throw when `messageName` has no `correlationKey`, because Zeebe rejects them. `startEvent` accepts `correlationKey`.
  - Conditions from the builder, from compact `expand` and in conditional events are normalised to FEEL with a leading `=`. Camunda 7 `${…}` goes through the JUEL converter.

- Updated dependencies [d2c39e6]
  - @bpmnkit/feel@1.1.2

## 1.9.0

### Minor Changes

- 671f55d: Add `Bpmn.export(defs, { validate })` and build-time checks for XSD-typed values (ids, booleans, retries).

## 1.8.0

### Minor Changes

- f6cc4ac: An agent with only `@bpmnkit/core` installed now finds the agent cards: the package ships `AGENTS.md`, `llms.txt` and `agent-cards/{bpmn,dmn,form}.md` (new `agents` field in `package.json`). The README opens with a pointer to them, the `.d.ts` has a `@packageDocumentation` and `@see` card links on `Bpmn`, `Dmn`, `Dmn.drd()` and `Form`, and builder errors and `lintDmn`/`lintForm`/`casen check` findings end with `agent-cards/<type>.md#traps`.
- 1ab40d0: `casen check <file...>` checks `.bpmn`, `.dmn` and `.form` files in one call, plus the form and decision references between them, with a rule id, element id and fix hint per finding (`--json`, `--deploy`, `--sketch`). Core adds `lintDmn(xml)` and `lintForm(json)`, and `OptimizeOptions.userTaskForms` to turn off the "user task needs a form" rule, which `casen lint` and `casen check` now report only under the deploy profile. `casen lint lint --profile sketch` skips all Camunda 8 deployability rules.
- f6cc4ac: Camunda 8.10 is now the default target: the BPMN builder stamps `executionPlatformVersion` `8.10.0` (was `8.9.0`), the form builder `8.10.0` (was `8.7.0`), the DMN builders `8.10.0` (was `8.5.0`) and the Camunda 7 migration `8.10.0` (was `8.8.0`). `.executionPlatformVersion("8.8.0")` and the migration's `executionPlatformVersion` option still override it. The agent cards no longer warn that 8.10 is not the default.
- 1ab40d0: Add `Dmn.drd()` builder for multi-decision DRDs: `decision()` returns typed handles, `requires` takes a handle or `drgId()` and throws at build time on unknown ids (listing valid ids, suggesting the id when a label is passed). `expandDmn` now throws on dangling `requires`.
- 1ab40d0: Auto-layout of new diagrams reads more hand-drawn: ~60 px column gaps (wider only where a flow or event label needs room, 100 px beside expanded containers), 60 px row gaps, branch rows that clear only the shapes they sit under, sub-processes aligned on their inner spine, gateway and event labels moved off the flows leaving them, branch conditions placed at the gateway exit, and routes that avoid running along unrelated flows. A participant-less primary process in a collaboration is now stacked below the pools instead of on top of them. `exportSvg` no longer wraps labels that fit their box and no longer draws the collapsed "+" marker on expanded sub-processes. Layouts that keep existing DI are unchanged.

### Patch Changes

- 1ab40d0: Compact `expand` derives ids for the event definitions it creates.
- 1ab40d0: Builder assigns deterministic ids to event definitions (Zeebe 8.10 rejects them without), new `deploy/event-definition-no-id` lint rule, and forms keep `conditional` and unknown component props on round trip.

## 1.7.0

### Minor Changes

- 1ecde83: `annotate(id, text, { side })` also takes `"left"` and `"right"`: auto layout puts the annotation beside the element.
  Auto layout packs loose nodes (such as ad-hoc tools) in a tighter grid. A tall sub-process hangs from the task line, so its flows stay straight.
- 1ecde83: Builder: `serviceTask({ linkedResources })` and the data-element methods `dataObject`, `dataObjectReference`, `dataStoreReference` and `dataAssociation`; new `ZeebeLinkedResource` type.
- 9ba0c65: `stripCamunda8(defs)` removes Zeebe/modeler extensions for vendor-neutral BPMN. `convertCamunda8To7(defs)` exports a Camunda 8 process to Camunda 7/Operaton on a best-effort basis and reports what it could not convert.
- 1ecde83: `update` patches edit event definitions (message name, error and escalation code, signal name, timer duration, date and cycle, condition) and multi-instance; `update_element` exposes them and the listener lists.
- 1ecde83: Element templates can bind `zeebe:calledElement`, `zeebe:calledDecision`, `zeebe:userTask`, `zeebe:formDefinition`, `zeebe:assignmentDefinition`, `zeebe:taskSchedule`, `zeebe:priorityDefinition` and `zeebe:script`; they were hard validation errors before. `applyTemplateToElement` writes them, and re-applying the same template removes any the new version no longer binds.
- 1ecde83: Zeebe coverage and agent edits.
  - `@bpmnkit/core`:
    - The builder now covers call-activity I/O mappings and variable propagation, multi-instance on every task type, execution and task listeners, user-task form keys, external references and embedded forms, and conditional events.
    - `applyBpmnOperations` update patches set user-task assignment, schedule, priority, properties and message correlation keys; an empty string clears a value.
    - `getZeebeExtensions` now reads everything the writer emits.
    - `applyTemplates` takes `omitDefaults`.
    - Annotations inside sub-processes get diagram shapes.
    - Multi-instance `completionCondition` is no longer dropped.
  - `@bpmnkit/proxy`: the MCP `update_element` tool applies these patches and reports unknown or misplaced keys.
  - `@bpmnkit/docspack`: `bpmnkit-docs` works in a fresh source checkout, and recipe pages are added.
  - `@bpmnkit/plugins`: the BPMN config panel handles user tasks that use a form key or an external reference.

## 1.6.1

### Patch Changes

- ab10779: Exclusive gateways created outside auto-layout now carry `isMarkerVisible="true"`, so the bpmn-js Viewer draws their "X": shapes from `expand()` of the compact format, the merge gateway inserted by the `flow/multi-incoming-task` fix, and the editor's `createShape`. `changeElementType` into an exclusive gateway sets the marker unless the shape already has a value (#251).

## 1.6.0

### Minor Changes

- fbd45f8: The process-text format reads and writes what an AI Agent chat needs: `form=<id>` on start and user nodes, `in.<name>=` and `out.<name>=` mappings, `# Name | camunda=8.10` for the target platform, `adhoc` containers with `inside=` tools, `note <id>: text` annotations and `doc <id>: text` documentation (an agent tool's description). A mapping value stops at a following `|` or `,`, a title tail that is not `camunda=…` stays in the name, and an unknown `inside=` resolves to the only ad-hoc sub-process. `compactify` keeps node outputs, a connector's `\n` in a `==` value is a line break, and `patchElement` sets form, mapping and documentation fields.

### Patch Changes

- 8bcc25a: `PROCESS_TEXT_GUIDE` lists the `adhoc` kind and gains a short example of an agent with a documented tool and a note.
- ca2129e: Auto-layout writes `isMarkerVisible="true"` on exclusive gateways, so the bpmn-js Viewer draws their "X". Re-layout (`applyAutoLayout`, `Bpmn.autoLayout`) now recomputes geometry only: DI ids, gateway markers, colours and other vendor attributes on shapes, edges and labels, and the diagram's and plane's own attributes carry over from the input (#250).
- fbd45f8: `pattern/gateway-no-default-flow` and `pattern/subprocess-no-error-boundary` report warnings instead of errors. Camunda's own reference diagrams trip both and its lint gate does not flag them, so a correct model now passes `--profile deploy` with 0 errors.

## 1.5.0

### Minor Changes

- 08d195e: Builder: `intermediateThrowEvent`/`intermediateCatchEvent` take a `linkName` option and emit a `linkEventDefinition`. Nothing auto-chains from a link throw and a link catch receives no incoming flow.

### Patch Changes

- 20d3d22: Builder: error, message, signal and escalation options on events inside sub-process content (sub-processes, transactions, ad-hoc and event sub-processes, and branches inside them, at any depth) now create root definitions and reference them by id instead of emitting dangling `*Ref` attributes.
- 45f449c: Layout: unconnected children of an expanded sub-process (e.g. the tools of an ad-hoc sub-process) are packed into a roughly square grid instead of a single column.
- da7fc42: Layout: boundary events are no longer docked on the top border of a named expanded sub-process (where its title is), boundary labels are placed beside the exit edge instead of across it, and events sharing a border are ordered so their handler routes do not cross.

## 1.4.1

### Patch Changes

- 4d8207c: The repository moved to github.com/bpmnkit/bpmnkit. Republished so each package's `repository`, `bugs` and `homepage` metadata and its npm provenance point at the new repository.
- Updated dependencies [4d8207c]
  - @bpmnkit/feel@1.1.1

## 1.4.0

### Minor Changes

- f11e88f: Script tasks that compute FEEL, from the line format and from change scripts.
  - `CompactElement.script` is a script task's FEEL expression, written as `zeebe:script` (with `resultVariable`) and read back by `compactify`; an `update` operation can patch it.
  - The line format takes `result=<variable>` and `feel=<expression>` (last, so the expression keeps its spaces and commas): `count[script Count open issues | result=openCount feel=count(issues[state = "open"])]`. `feel=` on a plain task makes it a script task; an expression that is not FEEL is kept and reported. `writeProcessText` writes them back.
  - `PROCESS_TEXT_GUIDE` tells the model that a step working only on process data — count, sum, filter, compare, format — is such a script task, reading what earlier steps stored with `result=`.
  - `parseProcessDelta` and `applyProcessDelta` (`@bpmnkit/editor`) read and apply `result=` and `feel=`, so the AI chat in the editor can add or change one.

### Patch Changes

- f11e88f: `parseProcessText`: a boundary leads only to the handling of what it catches. When a model writes the work that follows a task through its boundary (`read > err[boundary:error … | on=read] > handle`, then `err > count > post`), the ways out that are not named for handling (failure, error, notify, retry, … — the first when none is) move onto the task, and a bare end event the task led to is dropped. Before, the task got a "Process completed" end and the boundary forked into the handler _and_ the rest of the work — so "read issues, count them, post to Slack" counted and posted only when the read failed. The guide now states the rule too.

## 1.3.0

### Minor Changes

- ba14aa5: API cards: real endpoints of HTTP APIs for the REST connector, from an offline index.
  - **`@bpmnkit/connector-gen/api-index`**: the base URL, authentication and endpoints of 78 HTTP APIs (20,327 operations), built from the catalog's OpenAPI specs by `scripts/build-api-index.mjs`. It is one lazily loaded module per service (`API_SERVICES`, `loadApiService`, `loadApiServices`). Specs that state a non-permissive license are left out. Notion's catalog spec URL is fixed.
  - **`@bpmnkit/core/connectors`** (re-exported by `@bpmnkit/connectors`):
    - `selectConnectors(…, { apis })` offers the REST connector with an **API card** — the service's best-fitting endpoints — for a task that names a system without a dedicated connector, or one whose connector lacks the operation.
    - On an `http` line, `api=<service>` or a URL under the service's base URL gets the base URL, `{param}`s as FEEL, authentication with a secret placeholder, and required headers (`applyConnectorLines(…, { apis })`). A call the index lacks becomes a question.
    - New exports: `apiServicesIn`, `findApiOperations`, `rankApiOperations`, `findApiOperation`, `formatApiCard`, `formatApiOperation`, `apiUrl`, `apiAuthValues`, `apiSecretNames`, `apiBrand` and the `ApiService` types.
  - **`@bpmnkit/cli`**: `casen connector api "<request>"` prints the endpoints of the API a request names.
  - **`@bpmnkit/drop`**: the connect pass loads the services a request names and shows their endpoints to the model. `bench:generate` scores `mustCallUrls`, with new Notion and GitHub-workflow-runs golden prompts.

- ba14aa5: Connector tasks from the compact format now run on Camunda 8:
  - `CompactElement` gains `inputs` (`zeebe:input` mappings, target → source) and `modelerTemplate` (`{ id, version }`). Both round-trip through `compactify()` and `expand()`, so compact edits no longer drop a connector's configuration.
  - An HTTP connector task (`io.camunda:http-json:1`) with `url`, `method` or `authentication.*` in `taskHeaders` gets them as input mappings, where the connector reads them, with `authentication.type` defaulting to `noAuth`.
  - For a Camunda connector job type (`io.camunda:…`), `resultVariable` becomes the `resultVariable` task header instead of an output mapping of `response`, which the connector never sets. Other job workers keep the output mapping.
  - `Bpmn.restConnector()` stamps `zeebe:modelerTemplateVersion` `1`, the version of the bundled HTTP connector template, instead of `12`.
  - The CLI's `generate` help and the proxy's AI prompts teach `inputs` for HTTP calls instead of task headers.

- ba14aa5: The connect pass: generated and shared diagrams get their Camunda connectors configured.
  - **`@bpmnkit/core/connectors`** (re-exported by `@bpmnkit/connectors`): `selectConnectors({ text, tasks })` picks the connector cards for each task of a diagram, in code. A card qualifies when the task's name names the system, when the request names it and no other task does, or when the task's name shares a word with the connector's name. REST is the fallback for HTTP-call tasks. A task with no candidate is left out. `formatConnectorSelection` writes the picked cards as a prompt block. `applyConnectorLines` now changes only the inputs a line names when the element already carries the same connector.
  - **`@bpmnkit/drop`**: `POST /drop/api/connect`, on when `AI_CONNECT_MODEL` is set.
    - It picks the cards, asks the model for `with` lines only, and applies them on the server; with nothing to connect it is skipped without a model call.
    - The "Describe a process" generator runs it after every draft and change. Required inputs it left out become questions answered with one line, applied without a model.
    - Shared diagrams get **Add connectors** while editing, as one undoable change.
    - The first-draft prompt asks for one service task per outside system.
    - `bench:generate --connect` scores the connected diagrams. Ten connector golden prompts are added, and a crash at the end of golden-prompt runs is fixed.

- ba14aa5: Connector cards: one connector operation with only the inputs it uses, for a model's prompt.
  - **New functions.** `findConnectorCards(query)`, `connectorCards(id)`, `listConnectorCards()` and `formatConnectorCard(card)` are in `@bpmnkit/core/connectors`, re-exported by `@bpmnkit/connectors`. A card carries the operation's required and optional inputs (secrets and FEEL marked), the `values` that select it, and its modes (an authentication type, say), each with the inputs it adds. Plumbing such as retries, timeouts and TLS is marked `advanced`.
  - **Aliases.** `CONNECTOR_ALIASES` gives every bundled template a short, fixed alias (`http`, `slack`, `sqs-message-start`, …) and lists the dropdowns that choose its operation. Use `connectorAlias(id)` and `templateIdForAlias(alias)` to map between them.
  - **CLI.** `casen connector cards "<request>"` prints the best cards; `-o json` prints them as data.
  - **Fix: a hidden dropdown's default no longer switches inputs on.** Applying a template used every property's default when evaluating conditions, including dropdowns hidden by their own condition. Applying GitHub's "create issue" therefore reported 11 missing required inputs belonging to other operations and wrote ten `url` and ten `method` inputs. Only active properties count now, as in the Modeler.

- ba14aa5: The connector templates are refreshed from the Camunda marketplace: 133 templates, each at its newest version.
  - **Newest versions, not oldest.** The update script used to take the last entry of each template's version list, which the registry orders newest first, so every template was bundled at its oldest version (the HTTP connector at 1 instead of 18). It now takes the highest version. `Bpmn.restConnector()` stamps `zeebe:modelerTemplateVersion` `18` to match.
  - **20 new templates**, among them AI Agent Task and AI Agent Sub-process v2, the MCP start event, Databricks, App Integrations, AWS Bedrock AgentCore, and O365 email inbound events. The three IDP extraction templates are no longer in the registry and are gone.
  - **`zeebe:agentDefinition`** (Camunda 8.10) is a supported binding. It is applied by `applyConnectorTemplate`, `applyElementTemplate` and `applyTemplateToElement`. `ServiceTaskOptions` and `AdHocSubProcessOptions` take `agentDefinition: { agentType }`, `ZeebeExtensions` has `agentDefinition`, and `getZeebeExtensions()` reads it.
  - **`Configuration` properties** (Camunda 8.10 reusable connection credentials) validate. They bind like any input, and `TemplateProperty.configurationTemplate` names the credential kind.
  - **Renamed input keys.** Newer inbound templates give their properties explicit ids, so their input keys changed, e.g. `message.correlationKey` → `correlationKeyProcess`, `correlationKeyExpression` → `correlationKeyPayload`, `message.name` → `messageNameUuid`. The bindings are unchanged.

- ba14aa5: `with` lines: a language model configures Camunda connectors in the line format.

  ```
  with notify: slack chat.postMessage | token={{secrets.SLACK_TOKEN}} | data.channel=#ops | data.text== "Order " + orderId
  with fetch: http GET https://api.example.com/orders | result=order: response.body
  ```

  - **`@bpmnkit/core`** parses them, without the catalog. `parseProcessText` returns `connectors`, each with the element it names. `parseProcessDelta` returns `connectors` too. `parseConnectorLine` is exported. `writeProcessText(defs, { connectorLine })` writes an element's connector back as a `with` line.
  - **`@bpmnkit/core/connectors`** resolves and applies them, re-exported by `@bpmnkit/connectors`:
    - `applyConnectorLines(definitions, lines)` applies each line through `applyTemplateToElement`. A plain task becomes the connector's service task, and inbound templates work on events.
    - `resolveConnectorLine` repairs a near-miss alias, an operation given by its last dotted part or by the input that selects it, a short key, and `http POST <url>` written without keys. It turns `result=name[: expr]` into the right result header, and a credential written as a value into a `{{secrets.…}}` placeholder.
    - A required input left out becomes a question with a line to finish.
    - `connectorLineFor(element)` writes an element back as a line, and `CONNECT_GUIDE` is the connect pass's system prompt.
  - **`@bpmnkit/editor`'s `applyProcessDelta`** applies a script's `with` lines when given `applyConnectors: applyConnectorLines`, and returns `questions`.
  - **Fix:** template conditions of the form `isEmpty` (Camunda 8.10 templates with a saved-credential picker) are evaluated. They used to count as always true, in the applier and in the editor's property panel, so the URL input of the HTTP connector was active twice.

- ba14aa5: The connector catalog moved into core as `@bpmnkit/core/connectors`: `listConnectors`, `searchConnectors`, `getTemplate`, `applyConnectorTemplate`, `applyElementTemplate`, `applyTemplateToElement`, `validateElementTemplate` and the template types, with the Camunda 8 out-of-the-box templates as `BUNDLED_CONNECTOR_TEMPLATES`. It is a separate entry, so `@bpmnkit/core` itself does not grow.

  Core's templates leave out icons, groups, tooltips and placeholders, which only a property panel draws. `@bpmnkit/connectors` keeps its API and re-exports core's, storing only those parts and putting the full templates back together: `getTemplate`, `applyConnectorTemplate` and `CAMUNDA_CONNECTOR_TEMPLATES` still answer with full templates, icons included. It no longer depends on `@bpmnkit/feel`, and a bundle that imports it is slightly smaller than before, since the catalog is not shipped twice.

  `pnpm update-connectors` writes both halves from one fetch, writes nothing when the registry is unchanged, and runs weekly in `.github/workflows/connector-templates.yml`, which opens a pull request.

- ba14aa5: Prove a generated process runs, and list the secrets it needs.
  - **`@bpmnkit/engine/testing`**: `dryRun(definitions, { processId, variables, response })` runs a process once from start to end with every connector and job mocked. It delivers the messages it waits for and moves the clock for timers. It reports `reachedEnd`, the path, the connectors passed, and where and why it stopped.
  - **`@bpmnkit/core`**: `listSecrets(definitions)` lists every `{{secrets.X}}` / `camunda.secrets.X` a diagram reads, with the elements that read it.
  - **`@bpmnkit/cli`**: `casen synth --check` dry-runs the compiled processes and lists their secrets. A process that cannot reach its end fails the command.
  - **`@bpmnkit/drop`**: drafts with connectors show their secrets and a dry-run result. `bench:generate --connect` dry-runs each connected diagram.
  - **`@bpmnkit/studio`**: **Try it** runs a model on the local engine, sending only GET requests for real and simulating everything else.

### Patch Changes

- ba14aa5: Connect pass fixes from its first real benchmark.
  - **Card selection** (`selectConnectors`):
    - A connector the request names is no longer crowded out by another connector's operations, so SendGrid shows up for an email task.
    - A connector naming a system nobody asked for ranks lower (Azure OpenAI for "OpenAI").
    - Deprecated templates are no longer offered.
    - A task that names only an API ("Call Stripe REST API") gets endpoints that match the request.
    - A REST call the request asks for reaches the task it is for.
  - **The `with`-line resolver** now repairs:
    - a line copied from an API card's head;
    - `{{variable}}` and `${variable}` written instead of FEEL;
    - a `{{param}}` in a path;
    - a path written without `api=`.

    A short alias no longer matches another connector two letters away.

  - **Drop:**
    - A line is matched to its node by id in any case. If the id names no node, or a node no card was offered for, the line goes to the task its connector fits; with several, to the one whose name shares the line's words.
    - A second line for a node is reported.
    - A line missing its `with` is kept.
  - **More resolver repairs:** a line starting with an HTTP method is read as a REST call, and `==#channel` is read as the text it is.
  - **Drop, degenerate answers:** an answer of nothing but `!` (gpt-oss-120b's token 0, about 1 draft in 20 in the benchmarks) is given up on before it reaches the reader. The fallback model answers instead, or the reader is told to try again.
  - **More near misses repaired:** a line naming its node by label, a line without the colon after its id, headers written as text, and a system named in the singular ("Google Sheet").
  - **From the fourth benchmark:** a service of the API index written as the alias (`stripe POST /v1/refunds`) is read as a REST call to it. Several inputs in one `|` part (`region=… functionName=…`) are split, and a `*` copied from a card is dropped. In Drop, a line naming a flow (`start > summarize:`) is read as one for its last node, and a line that copied the node's kind (`service Run AWS Lambda …`) gets the node's first card.
  - **Drafting repairs:** `parseProcessText` reads an id written with spaces before its bracket (`call back[…]`) as one id, and makes a catch event named for a call it makes ("Send to SQS") a service task. `selectConnectors` ranks the request's system first on a task that names one the request does not ("Post summary to Slack" when the request says Teams). Drop's drafting prompt asks for the system the description names.
  - **From the fifth benchmark:** a bracket left open is closed where the name ends, and an id declared again after an arrow with a name of several words is a new node. `selectConnectors` leaves out an API card when the dedicated connector covers the request as well as the index does, and leaves out connectors that only share a word with a task that names its system. In Drop, `with` lines run together on one line are split.
  - **From the sixth benchmark:** the resolver reads an SDK call (`chat.completions.create`) as the operation it starts with, and keeps the path an `api=` line completes over a FEEL `url=`. `isConnectorAlias` is exported. In Drop, a line with the node's id in the alias's place, a copied `[declaration]`, a label before the alias, a flow with free text, or an alias no connector has is repaired, and a misplaced line may take a task from a line whose connector is not offered there.
  - **From the seventh and eighth benchmarks:** `parseProcessText` reads numbers as ids (`n1`), a line starting with an arrow as continuing the path above, and a space before an arrow's label. `selectConnectors` gives a service only the request names to no task that names another system. The resolver spells an API path's words as the service does, reads `${x}` inside FEEL as `x`, and reads an operation the connector lacks as the one sharing the longest start with it. Drop splits a flow of connector steps written on one line, and drops the connect guide's example lines when a model copies them.
  - **Bench:** a golden prompt's `mustContainTaskTypes` entry may list alternatives. Prompt 10 accepts SendGrid or the Email connector, and prompt 20 the OpenAI or the AI Agent connector.
  - **From the ninth benchmark:** `parseProcessText` reads a kind and a name without brackets after an arrow as a declaration. `selectConnectors` no longer makes a connector a candidate by a generic word alone (request, document, file, data, report, record, form). In Drop, a `with` line naming no connector gets the node's first card.
  - **API ranking:** `rankApiOperations` no longer counts the parts of a service's name ("git" and "hub" of GitHub) and weighs a word most of a service's operations share down, so "List failed GitHub Actions runs" ranks the workflow runs endpoint first. `selectConnectors` lets a dedicated connector's operation cover a task only when its verb and resource fit, and compares the same words in its request check. Drop's drafting prompt asks for tasks named in the description's own words.
  - **From the tenth benchmark:** the resolver reads an API card's summary written where the path goes as that operation. In Drop, an unknown alias read as a REST first card keeps the line's method and path, with the task's API.
  - **Drafting:** the line format gains `each=<list>` (a multi-instance task or sub-process) and `after=<duration>` (a timer's duration; also read from a timer's name), carried by `CompactElement.multiInstance` and `CompactElement.timerDuration`. An attribute written before the bar is read. The guide's example shows a parallel split, `each=` and a timer boundary. Drop's drafting prompt gives a REST call an error boundary.
  - **Drafting, after the bench:** the guide's example is its original four lines again, as glm copied example lines into unrelated processes; parallel work, deadlines and `each=` are taught as rules. A pass-through `and`/`or` node named like a step becomes a task, and pass-through gateways left by a removal are removed too.
  - **Drafting repairs:** a step named for each or every item ("Send email to each stakeholder") is multi-instance over the list, and a DMN decision's unlabelled outcomes split with an xor instead of running in parallel. Drop reads a diagram line copied before the colon as a `with` line, and keeps a copied guide example where its connector was offered.
  - **More drafting repairs:** `after=` on an event that is not a timer makes it one, ISO durations are read in lower case, and a boundary without `on=` that one task is drawn into goes on that task.
  - **Drop checks each draft against its request:** when the request names a DMN decision, a time limit, a failure or REST call to handle, parallel work, a step per list item, a person's work or a message to wait for that the draft has no element for, one change request asks for exactly that, and its answer is kept only when it fills a gap without losing an element. `bench:generate` runs the same check (`--no-check` to leave it out).
  - **Drafting repairs from the draft check:** steps in a row between two `and` nodes run in parallel, a catch event with `on=` a task is a boundary event (and the arrow from that task into it is dropped), and a named gateway with `each=` is a task run per item. `bench:rescore` re-evaluates completions the check dropped.
  - **From the five-run bench:** a URL written where a `with` line's alias goes is a REST call to it, and a method after the service in `api=` (`api=github GET`) is the call's method.

## 1.2.0

### Minor Changes

- 0afd35e: Describe-to-diagram: change a draft by asking, and answer the parser's guesses.
  - `parseProcessText` returns `questions`: the guesses it had to make that only the reader can confirm. These are a made-up condition variable, a default branch it picked, branches it put in parallel, a question answered one way only, a task left out, a loop exit it added, and an event given a message trigger. Each has ready answers where there are any, and a `draft` to finish, all written as change requests. New type `ProcessTextQuestion`.
  - Drop: once drawn, a draft takes change requests. `POST /drop/api/generate` accepts `{ description, diagram, change }`, and the model writes the whole diagram again with the change made. The page lists the parser's questions under the diagram, sends an answer as a change, and can undo each change.
  - Drop: a working indicator on the canvas while a request runs, with the seconds counted until the first line.
  - Drop: only lines in the diagram format are streamed back from the model, and each IP may make at most 40 model calls an hour (migration `0008_ai_generate_calls`).
  - Drop: with `TURNSTILE_SECRET` set, describe-to-diagram asks for one Turnstile challenge per 30 minutes, then carries a signed pass.
  - `bench:generate --edits` measures changes on 10 cases, including how much of the draft each answer keeps.

- 48e48de: `expand()` rejects a compact diagram that cannot become valid BPMN instead of emitting broken XML. It checks for:
  - a flow or boundary event that names an element outside its scope
  - a duplicate id
  - a missing element or flow id
  - an unknown `eventType`

  It used to drop an unknown `eventType` silently. The error lists every problem in one message, so a model-written diagram can be sent back for repair.

- 78ccbf9: Change an existing diagram from a model's answer, keeping its layout.
  - `writeProcessText(defs)` (core) writes the first process of a document in the line format, so a model can read a diagram someone drew. Nodes are written under short name-derived aliases, returned with the text as an alias → element id map. Sub-processes are written as the fixed kinds `sub` / `adhoc` / `transaction`, and complex gateways as `complex`. Lanes, data objects, annotations and the inside of a sub-process are left out.
  - `parseProcessDelta(text)` and `PROCESS_DELTA_GUIDE` (core) read a change script: the line format, but only what changes. It adds `- x` / `- a > b` removals and `@n ids` lines that tie a change to a feedback item. It never throws, and it keeps conditions as written.
  - `applyProcessDelta(defs, delta, { aliases })` (editor, also in `@bpmnkit/editor/headless`) applies a change script through the editor's modelling functions:
    - New nodes are placed beside what they follow.
    - An insert between connected nodes replaces their flow, keeps its condition or default, and moves only the shapes right of it.
    - Removing a node joins its neighbours.
    - New nodes join their lane.
    - Anything the script does not mention is unchanged, down to the byte.
  - `parseProcessText` and `parseProcessDelta` now share one path tokenizer and one FEEL check. The FEEL check is exported as `conditionOrLabel`. `parseProcessText`'s behaviour is unchanged.
  - A node retyped into a service, send or business rule task, and a new business rule task, gets the job type or decision it needs to deploy: the written id, as in a parsed draft. Each one is listed in `fixes`.
  - A removal line takes one id, a comma-separated list, or `a > b`. A prose bullet ("- review is removed") is a problem and removes nothing.
  - An `@` line can name a node the same script removes; it resolves to the removed id.
  - Removing the only step on a branch of a parallel split or event-based gateway no longer joins its neighbours into an empty branch.

- 48e48de: New `parseProcessText(text)`, `createProcessTextStream()` and `PROCESS_TEXT_GUIDE` add a line format for a language model to write a new process in, for example `a[start Placed] > b[user Check order] > c[end Done]`. It costs about a quarter of the output tokens of minified compact JSON, and it can be drawn while it streams.

  The parser never throws, and its result always expands. It generates flow ids, joins branches that meet at a task, marks the lone unconditioned branch of a split as the default, and adds missing start and end events. It reports every line it could not use.

### Patch Changes

- 48e48de: `parseProcessText` recovers the grammar drift seen in real model answers instead of discarding it:
  - A node whose kind is missing, such as `start[Order placed]`, keeps its full name and is typed from its id: `start…` becomes a start event, and `end…`, `done…` or `finish…` becomes an end event.
  - A name written where the trigger goes, such as `start:order received`, is read as part of the name.
  - The synonyms `event`, `parallel`, `exclusive`, `gateway`, `inclusive`, `decision`, `dmn` and `human` are accepted as kinds.

  A branch condition that does not parse as FEEL, such as `applicant is eligible`, is kept as the branch label and reported, instead of becoming an expression that fails at deploy time.

  `PROCESS_TEXT_GUIDE` shows two FEEL condition examples and spells out `rule (DMN decision)` and `catch (wait for message or timer)`.

- 48e48de: `parseProcessText` handles more of what real model answers do. Each rule below was replayed on recorded benchmark answers before it was kept:
  - An id used but never declared becomes a task named from the id (`send_email` becomes "Send email"). Its flows and boundaries are kept instead of dropped.
  - An id declared again after an arrow, with a different kind or name, becomes a new node (`done_2`). A bare reference to the id after that means the newest node.
  - Restated exactly, or at the start of a line, the id means the node already there.
  - A boundary event is always a new node, attached to what its `on=` meant before it was declared.
  - `>(label) > next` and `id [spec]`, with a space before the bracket, both parse.
  - A rule task without a decision takes its id as decision id.

- 502cc73: `parseProcessText` keeps the structural rules `lintDiagram` checks, whatever the model wrote.
  - Every node is on a path from a start event. A task or gateway nothing leads to continues the latest path that stops short of an end event. What is still unreached is left out and reported, and is never drawn as a loose node.
  - A gateway with one way in and one way out is removed.
  - A task or event with several ways out gets an xor split when its branches are labelled, and a parallel split when they are not.
  - Joins match the split they close. A gateway that both joins and splits gets its own join.
  - Every decision has one default, and every other branch has a FEEL condition. A branch written in prose gets a condition on a variable named for the gateway's question.
  - Unnamed elements are named.
  - Only the first blank start event is kept. An event-based gateway with one way out becomes a catch event. A flow from a node to itself is refused, and a loop with no way out gets an exit.
  - A branch drawn into a boundary event continues to the path that boundary leads to.
  - A loop with no decision loses the flows that close it, so every path ends. A link event in a path becomes a plain event.
  - Unlabelled flows from one node that all wait, at least one on a catch event, become a race behind an event-based gateway.
  - A catch or boundary event written without a trigger becomes a message event.

  `PROCESS_TEXT_GUIDE` teaches these rules. `pattern/gateway-single-outgoing` no longer flags join gateways.

## 1.1.0

### Minor Changes

- 56ad670: A team's `.bpmnlintrc` is honoured. `casen lint` and the VS Code Problems panel use the nearest `.bpmnlintrc`, starting in the diagram's folder. They apply its rule levels, including `off`, to BPMN Kit's equivalent findings. When the project has `bpmnlint` and `bpmn-moddle` installed, they run the project's own bpmnlint instead, so `bpmnlint-plugin-*` rules work too. BPMN Kit does not show its own finding a second time for any rule that bpmnlint ran.

  `@bpmnkit/core` adds `parseBpmnlintConfig`, `resolveBpmnlintConfig`, `applyBpmnlintConfig`, `normalizeBpmnlintRuleName`, `bpmnlintRuleForFinding` and `BPMNLINT_RULE_MAP`, all pure and dependency-free. `lintDiagram` accepts `bpmnlint` and `bpmnlintDelegated`. `LintDiagnostic` and `OptimizationFinding` gain an optional `bpmnlintRule` field, and `LintReport` gains an optional `bpmnlintUnsupported` field. `@bpmnkit/core/node` adds `findBpmnlintrc`, `readBpmnlintrc`, `runBpmnlint` and `prepareBpmnlint`. bpmnlint is loaded with a dynamic `import()` from the project and is never a dependency.

  All 28 bpmnlint built-in rules are mapped. 19 of them are new native checks, which run only when a `.bpmnlintrc` enables them, so the default report is unchanged. Rules that cannot be applied (plugin rules, unknown rules, `plugin:` configs without bpmnlint installed) are reported, not ignored.

  `casen lint` gains `--no-bpmnlintrc` and prints the rule name for each governed finding. The VS Code extension gains the `bpmnkit.lint.bpmnlintrc` setting.

- 56ad670: The process builders now write a message catch's `zeebe:subscription` (its `correlationKey`) on the `bpmn:message` it refers to, where Zeebe reads it and where its schema allows it, instead of on the receive task, intermediate catch event or boundary event. Camunda's own linter rejects the old placement. Generated XML for models built with a `correlationKey` changes accordingly, which moves their `semanticHash`; released as a minor by decision of the maintainer, since the old output did not match Camunda's schema. If one message is used with two different correlation keys, which Zeebe cannot express, both subscriptions stay on their elements and lint reports them.
- 56ad670: Lint now checks a diagram against the Camunda 8 version it targets, as Camunda Modeler does with `@camunda/linting`. Its findings (`compat/…`, in the existing `deploy` category) read `modeler:executionPlatformVersion` and report two kinds of problem. The first is a construct the target version cannot run, for example `Ad-hoc sub-process "Tools" needs Camunda 8.7 or newer; this model targets Camunda 8.6.` The second is a property the target version requires, such as a timer value that does not parse or an error without an error code. The version table comes from `bpmnlint-plugin-camunda-compat` 2.61.0: 62 of its 65 rules are reproduced, and the other 3 are covered by existing findings. A problem that a `deploy/*` check already reports on the same element is not repeated. The check runs with the `deploy` category in `optimize()`, `lintDiagram()`, `casen lint`, the editor's lint panel and the VS Code Problems panel. A model with no Camunda 8 version gets no `compat` findings.

  A `.bpmnlintrc` that extends `plugin:camunda-compat/camunda-cloud-X-Y` now runs this check against version X.Y and is no longer reported as "not applied". `camunda-compat/<rule>` entries re-level or turn off its findings. When the project's own bpmnlint runs the plugin, BPMN Kit's findings step aside.

  `@bpmnkit/core` adds `analyzeCamundaCompat`, `splitCamundaCompatConfig`, `applyCamundaCompatConfig`, `normalizeCamundaVersion`, `CAMUNDA_COMPAT_RULES`, `CAMUNDA_COMPAT_VERSIONS` and `CAMUNDA_COMPAT_PLUGIN_VERSION`. `isCamundaCompatFinding` tells these findings apart. `OptimizeOptions` gains `camundaVersion`; `OptimizationCategory` is unchanged, since widening a union the API returns would be a major change.

- 56ad670: Camunda 7 → 8 model migration. `casen migrate c7 <files...>` converts Camunda 7 models to Camunda 8. It writes `<name>.c8.bpmn` beside each input, or writes into `--out <dir>`, and never overwrites a file without `--force`. It reports every Camunda 7 construct as `convertible`, `manual` or `unsupported`, with the Camunda 8 equivalent. `--check` writes nothing and exits 1 while manual or unsupported findings remain. `--format json` gives the report as JSON.

  `@bpmnkit/core` adds `convertCamunda7(definitions, { executionPlatformVersion? })`, `analyzeCamunda7` and `translateJuelToFeel`, all pure and dependency-free. They convert external tasks, IO mappings, conditions, timers, user-task assignment, schedule, priority and forms, decisions, call-activity variable passing, multi-instance collections, FEEL scripts, version tags and properties. Java delegates get a job type from a documented naming rule and keep the original as a task header. JUEL becomes FEEL only when the translation is provable; any other expression is kept and reported as manual.

- 56ad670: Diagram labels now render in their `BPMNLabelStyle` font. A `BPMNLabel` whose `labelStyle`
  references a `<bpmndi:BPMNLabelStyle>` is drawn in that style's `dc:Font` — family (with the
  default stack behind it as fallback), size in px, bold, italic, underline and strike-through —
  by the canvas, by `exportSvg`, and in the editor's inline label editor. Wrapping and line height
  follow the resolved size, so a bigger or smaller font breaks lines accordingly; label positions
  still come from the DI bounds. A label without a `labelStyle`, or with one that names no style,
  keeps the default font: BPMN DI defines no diagram- or plane-level default style.

  `@bpmnkit/core` (minor, new exports): `collectLabelStyles(defs)` indexes the document's label
  styles by id, `resolveLabelFont(label, styles)` picks the one a DI label references, and
  `labelFontCss(font, defaultFamily, defaultSize)` turns it into CSS values; types `BpmnLabelFont`
  and `LabelFontCss`.

  `@bpmnkit/canvas` (patch, a rendering fix): `RenderContext` gains an optional `labelStyles`,
  filled by `buildRenderContext`.

  `@bpmnkit/editor` (patch): moving an external label with `setLabelPosition` no longer drops the
  label's `labelStyle` reference and other `BPMNLabel` attributes.

- 56ad670: Opens and round-trips all 22 OMG BPMN Model Interchange (MIWG) reference models.
  - **Parses DI elements that omit the optional `id` or `bpmnElement`** — seven reference
    models failed to open. An absent one reads as `""` and is written back absent.
  - **Writes a document whose default namespace is BPMN with unprefixed names.** It used to
    write `<:process>`, which is not XML.
  - **Keeps** a default flow on an activity, the `name` of `<definitions>` and of a
    collaboration (new `BpmnCollaboration.name`), documentation and unknown children on
    sequence flows (new `BpmnSequenceFlow.documentation` / `unknownChildren`), documentation and
    extensions on data associations, the `id` of a multi-instance loop, empty timer parts and
    conditions (new `BpmnConditionalEventDefinition.conditionAttributes`), and diagram
    interchange from other tools: label styles, and attributes on diagrams, planes, labels and
    waypoints (new optional `unknownAttributes` / `unknownChildren` on the DI types).
  - **`exportPreserving`** keeps a number's original spelling (`30.0`) and empty elements such
    as `<extensionElements/>` when re-reading proves the model unchanged. `preserveFormatting`
    gains the `equalNumbers` and `droppedEmptyElements` options behind this.
  - **`reconcileCompact`** treats an empty flow label or condition as none, instead of deleting
    and re-adding the flow and losing its extensions.

- 56ad670: Process documentation export: a document to circulate, built from the model.

  `@bpmnkit/core` adds `renderDocumentationHtml`, `renderDocumentationMarkdown` and `renderDocumentationDocx`. They take parsed definitions plus optional DMN decisions and forms. The HTML is self-contained and print-ready: an inline SVG diagram on a landscape page, a table of contents, and a section per process or pool. Each section has its lanes, a steps table and a detail block for every element in flow order: type, documentation, lane, job type, headers, mappings, called decision, called process, form, assignment, timers, messages, errors and the conditions on outgoing flows. The decision tables and form fields follow. Print → Save as PDF gives a clean PDF on A4 or Letter. Markdown has the same content without the diagram. The Word file is a small hand-written OOXML package with the diagram as SVG. `buildProcessDocumentation` returns the structured content, and `documentationToHtml`, `documentationToMarkdown` and `documentationToDocx` render it. Output is deterministic and all model text is escaped.

  `@bpmnkit/editor`: the HUD's More menu has **Export documentation…**. It offers a print view, HTML, Markdown and Word. The new `getDocumentationContext` option on `initEditorHud` supplies the linked decisions and forms. All new strings go through the editor's `translate` hook.

  `@bpmnkit/cli`: `casen doc export <file.bpmn> [linked .dmn/.form…] --format html|md|docx [--out] [--title] [--paper a4|letter]`.

  `@bpmnkit/drop`: a shared drop has a **Docs** button for anyone who can read it. It documents the drop's BPMN file together with every DMN and form file in the drop.

- 56ad670: Typed code generation from BPMN, and a worker contract check.

  `@bpmnkit/core` adds `generateProcessTypes(definitions | definitions[], options?)`, which returns TypeScript source, and `extractProcessContract`, which returns the same contract as data. Both are pure and deterministic. The source types the process ids and every static job type: its input variables, its output, its task headers as literal types, and the error codes that catch events handle. It also types message names (with correlation keys), signal names, error codes and escalation codes, and a `JobTypes` map for typed workers. Values are `unknown` and keys are exact. The typed workers guide documents the rules.

  `casen generate types` (`casen gen types`) writes the file from BPMN files, directories or globs. `--check` exits 1 when the file is stale. `--check-workers <glob>` reports BPMN job types that have no worker and worker registrations that match no job type. This scan is a heuristic. `--strict` makes it exit 1 on a mismatch.

  `@bpmnkit/worker-client`: `createWorkerClient<JobTypes>()` types `job.variables`, `job.complete()`, `job.throwError()` and the new `job.customHeaders` by job type. Without a type argument, the client is untyped as before.

### Patch Changes

- 56ad670: All 28 bpmnlint built-in rules now report exactly the elements bpmnlint reports. The seven
  that were approximate (`conditional-flows`, `fake-join`, `label-required`,
  `no-gateway-join-fork`, `no-implicit-end`, `no-implicit-start` and `superfluous-gateway`)
  now check inside embedded, event and ad-hoc sub-processes and transactions, and apply
  bpmnlint's exemptions: link events, compensation handlers and boundary events, event
  sub-processes, the contents of ad-hoc sub-processes, data objects and data stores.

  A patch, because it fixes the compatibility layer to do what its documentation promises. The
  default `casen lint` report does not change: the new native checks
  (`feel/missing-condition`, `naming/missing-label`, `flow/implicit-end`, `flow/implicit-start`,
  and `flow/multi-incoming-task`, `flow/mixed-gateway` and `flow/redundant-gateway` inside
  sub-processes) run only when a `.bpmnlintrc` enables their rule. While a config sets
  `conditional-flows`, `label-required`, `no-implicit-end` or `no-implicit-start`, the native
  check replaces BPMN Kit's own finding for that concern (`feel/empty-condition`, the
  `naming/unlabeled-*`, `naming/split-gateway-no-label` and `naming/missing-flow-condition`
  findings, `flow/dead-end`, `flow/unreachable`), which looks at a different set of elements.
  `BpmnlintRuleMapping` gains an optional `replaces` field that lists them.

  A test now runs real bpmnlint beside BPMN Kit under `bpmnlint:all` on every `.bpmn` file in
  the repository (43, the MIWG models included) and requires the same elements for every rule.

- 56ad670: The Camunda version check now covers every rule of `bpmnlint-plugin-camunda-compat` 2.61.0: 62 of its 65 rules are reproduced, and 3 are reported by existing findings. New are `compat/feel-compatibility` (a FEEL built-in newer than the target, from `@camunda/feel-builtins`), `compat/variable-name`, `compat/secrets`, `compat/unresolvable-secret-reference`, `compat/connector-properties`, `compat/duplicate-execution-listener-headers`, `compat/link-event`, `compat/no-loop`, and the agent rules `compat/agent-fromai-contract` and `compat/agent-tool-output-key`. These keep the plugin's messages. A `.bpmnlintrc` that configures them no longer lists them as not applied. When bpmnlint's own `link-event` runs, its `flow/link-event-mismatch` finding stands in for `compat/link-event` on the same element.
- 56ad670: Keep the attributes of `<documentation>` (`id`, `textFormat`) on round trip, in a new optional `documentationAttributes` field next to `documentation`. This was the last content loss on the OMG MIWG reference models. `semanticHash` of a model whose documentation carries attributes changes accordingly.
- 56ad670: A `fromAi()` call that Zeebe rejects at deployment now fails `Engine.deploy` with Zeebe's message, and nothing is deployed. Before, the call or its argument was left out of `adHocSubProcessElements`. The rules are those of Zeebe's `FromAiTaggedParameterExtractor`: the value must be a reference, the description and type must be string literals (`null` too is rejected), and the schema and options must be contexts of literals. The message is `Failed to extract ad-hoc activity parameters for element '<id>'. Expected fromAi() parameter 'description' to be a string, but received '10'.`, as Zeebe's `AdHocSubProcessTransformer` builds it. Reebe rejects the same calls with the same message.

  `buildAiAgentSubProcess` wrote `null` as the schema of an optional tool parameter without a schema (`fromAi(toolCall.urgent, "…", "boolean", null, { required: false })`). Zeebe rejects that deployment. It now writes an empty context, `{}`, which Zeebe accepts and leaves out of the tool's parameters.

  Both are patches: they fix output that Zeebe does not accept. `Engine.deploy` throws only for models that Zeebe would not deploy.

- 56ad670: Keep foreign attributes (for example `camunda:collection`, `camunda:errorCodeVariable`, `camunda:type`) on event definitions and multi-instance loops. They were dropped on parse; they now travel in an optional `unknownAttributes` field and are written back.
- 56ad670: Auto-layout no longer draws connections through shapes. Layout output changes; `semanticHash` does not, so per the stability policy this is not a breaking change.
  - A final routing pass checks every sequence flow, message flow and association on each plane. A connection that runs through (or along the outline of) a shape it is not related to is re-routed by an obstacle-aware orthogonal search, with bends and crossings charged as extra length. The sequence-flow router uses the same search as its last resort.
  - Detour routes dock on the side of each shape that faces the detour. Before, a route whose detour ran between its two ends docked on the far side of one of them and cut across that shape.
  - Pools with lanes are framed by the extent of their lanes. Before, the frame took the first (tallest) lane's position and the sum of all lane heights, so a pool whose tallest lane was not its top lane, or whose lanes were nested, was drawn offset from its own content.
  - Pool ordering also weighs where each message leaves its pool, so a partner pool goes on the side its messages leave from and message flows cross less of the process.
  - Text annotations are packed clear of routed connections, and their association lines avoid crossing them.

  On bpmn-auto-layout's 160 test fixtures: connections through other shapes 41 → 0, through their own endpoints 83 → 0, edge crossings 234 → 184. Median runtime is about the same (0.3 ms).

- 56ad670: - `deploy/message-catch-no-correlation` accepts a correlation key on the referenced
  `bpmn:message`'s `zeebe:subscription`, where Camunda reads it and Camunda Modeler and
  `applyTemplateToElement` write it. It used to flag every such catch.
  - Variable-flow analysis takes FEEL's built-in names from `@bpmnkit/feel`, so newer
    built-ins such as `is empty`, `partition` or `fromAi` are no longer reported as undefined
    variables.
  - The bpmnlint rules `no-implicit-split` and `superfluous-label` recognise a default flow on
    an activity, and now match bpmnlint exactly.
- 56ad670: Each README now shows the package's product tier (Core, Tools or Experimental) and what that tier promises. The `@bpmnkit/reebe-wasm` README and description say that Reebe is a dev/test engine, not for production: a clean-room implementation of the Zeebe API, not affiliated with Camunda.
- 56ad670: - `@bpmnkit/patterns/templates` (new export): 25 runnable Camunda 8 process templates — order
  to cash, approvals, onboarding, incidents, documents, SLAs, sagas, human-in-the-loop and seven
  AI agent patterns — each with DMN/forms where used and a `.bpmn.tests.json` scenario set that
  passes on `@bpmnkit/engine`'s `runScenario`. `ALL_TEMPLATES`, `TEMPLATE_CATEGORIES`,
  `getTemplate`, `templatesInCategory`, `templateFiles`, `listJobTypes`. The package now
  depends on `@bpmnkit/core`.
  - `casen template list [--category]` and `casen template use <id> [dir] [--force]` write a
    template's files into a project.
  - Core: `receiveTask(..., { correlationKey })` now writes the `zeebe:subscription` it
    documented; it was silently dropped, so the task failed `deploy/message-catch-no-correlation`.
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
  - @bpmnkit/feel@1.1.0

## 1.0.0

### Major Changes

- 0ba6ef6: **1.0.0.** These twelve packages now carry the stability promise at
  https://bpmnkit.com/docs/getting-started/stability.

  A 1.0.0 is not a rewrite, it is a commitment: from here, `^1` means an upgrade will not move
  your code, and anything that would — a removed export, a narrowed return type, a generated
  document whose `semanticHash` shifts for the same input — waits for a 2.0.

  The bar was three things: a test suite that would catch the package's own breakage, a
  documentation page, and an API worth defending for a year. Twelve of the twenty-six published
  packages clear it. The other fourteen stay on 0.x deliberately — most are short of the first
  two conditions, and the rest are worked examples, scaffolders or generated builds with no API
  of their own to freeze. Joining later costs nothing, since 0.x → 1.0 breaks no one, so the bar
  was applied strictly rather than generously.

  Membership is not only prose: it lives in `STABLE` in `scripts/published-packages.mjs`, and
  `check-packages.mjs` enforces both directions — nothing on the list may lack tests or a
  documentation page, and nothing at 1.0.0 or above may be missing from the list. `api-surface.json`
  records every export of every package in the set, and CI fails a pull request that removes or
  renames one without saying so.

  ### Breaking
  - **`@bpmnkit/core`** — `BuildOptions.strict` is removed. It had been a deprecated alias for
    `explicitJoins` since that option was renamed; rename the call and the behaviour is
    identical. Deliberately taken now rather than carried into 1.0, where it would have been
    stuck until a 2.0. (`applyBpmnOperations`' unrelated `strict` option is untouched.)

  ### Fixed
  - **`@bpmnkit/core`** — parse failures now throw `ParseError`, as the package has always
    documented. They threw a bare `Error` at 35 of the 36 throw sites across the BPMN, DMN and
    Form parsers, so the `if (err instanceof ParseError)` branch `errors.ts` tells callers to
    write never ran. Additive: `ParseError extends BpmnSdkError extends Error`, so code that
    caught `Error` is unaffected and the documented check starts working.
  - **`@bpmnkit/feel`** — the README's Quick Start could not run. `evaluate` takes an
    `EvalContext` (`{ vars }`), not a bare object; `highlightFeel` returns an HTML string rather
    than tokens to iterate; `formatFeel` takes a parsed node, not source text; `annotate` returns
    classified tokens, not an AST; and `ParseError` is `{ message, start, end }`. Four of eight
    rows in its API table were wrong.

  ### Added
  - **`@bpmnkit/feel`** — `builtinNames()` and `getBuiltin()` are exported, so an editor can
    enumerate the 88 built-in functions without reaching into `dist/`.
  - Documentation pages for `@bpmnkit/plugins`, `@bpmnkit/feel`, `@bpmnkit/connectors` and
    `@bpmnkit/ascii`, which had none.
  - `engines.node` on every package in the set; only two declared one before.

### Minor Changes

- d910fae: `createCompactStream()` reads a diagram out of a model's token stream, so it can be rendered while it is still being written.

  A model emits a diagram one character at a time, and the outermost `}` — the one `JSON.parse` waits for — is the last character it sends, so nothing downstream could use the seconds before it arrived. This does not parse the document: it takes complete `{...}` literals as they close and keeps the ones shaped like a `CompactElement` or a `CompactFlow`, which are the innermost objects and therefore the first to finish.

  ```typescript
  const stream = createCompactStream({ base: currentDiagram });
  const frame = stream.push(chunk); // null until the frame changes
  ```

  That is also what makes it indifferent to what it is reading: a `replace_diagram` argument, a fenced JSON block in prose, and the body of a `compose_diagram` snippet carry the same literals, and none of them has to be valid as a whole. A single pass with a brace stack reads each character once and considers each literal once, innermost first, so a sub-process is seen after the children it reclaims from the top level.

  Frames are advisory. `push` never throws, drops what it cannot place, and strips `isDefault` from a flow rather than throwing when the gateway it claims has not been written yet. On a recorded `claude` run the first renderable frame arrived 16% of the way into the tool argument, with 15 frames following.

  `/chat` sends those frames as `preview` events, which closes the gap the output-file watcher leaves: a process the model composes in a single tool call writes nothing to disk until that call returns. The claude adapter asks for `--include-partial-messages` when something is listening and forwards the argument fragments of `mcp__bpmn__*` calls, keyed by content-block index so another tool's arguments are never read as a diagram. Once the MCP server has written real state, its frames take over — they are the model's own, not a guess at an unfinished document.

### Patch Changes

- 0ba6ef6: Depend on sibling packages by caret range instead of an exact version.

  Every internal dependency was `workspace:*`, which publishes as an **exact** pin —
  `@bpmnkit/plugins` depended on `@bpmnkit/core` at exactly `0.4.0`, not `^0.4.0`. In a
  lockstep 0.x that is invisible. It stops being invisible the moment two BPMN Kit
  packages in one dependency tree disagree about which version of a third they want: npm
  and pnpm both satisfy that by installing **two copies**, and a second copy of
  `@bpmnkit/core` is not a duplicate of the first. Class identity, `instanceof`, module-level
  registries and TypeScript's structural-but-nominal-at-the-boundary types all quietly stop
  matching across the seam.

  `workspace:^` publishes `^0.4.0`, so a consumer resolves one copy. The change has to land
  before 1.0.0 rather than with it: widening a published range is itself a change to every
  manifest, and doing it as part of the 1.0 tag would mean the first stable release is also
  the one that moves everyone's dependency graph.

  The private apps in the workspace keep `workspace:*`. They are never published, so the
  range has no consumer to reach.

- Updated dependencies [0ba6ef6]
  - @bpmnkit/feel@1.0.0

## 0.8.0

### Minor Changes

- 191d4d2: `CompactFlow` can name a gateway's default flow. It carried `condition` but had no field for `bpmn:default`, so a model returning a `CompactDiagram` — the format BPMN Kit asks it for — could not mark a fallthrough branch however well it had read the documentation, and an exclusive gateway whose conditions are all false and which has no default deadlocks at runtime. `compactify` also dropped an existing default, so a round trip lost it.

  The branch carries `isDefault: true` rather than the gateway pointing at a flow id, because that is where its alternative, `condition`, already sits:

  ```typescript
  flows: [
    {
      id: "f5",
      from: "needsApproval",
      to: "approve",
      condition: "= total > 10000",
    },
    { id: "f6", from: "needsApproval", to: "fulfil", isDefault: true },
  ];
  ```

  `expand` turns it into the attribute, `compactify` reads it back, and `reconcileCompact` sets or clears it on a model it did not author. A flow marked `isDefault` that does not leave an exclusive, inclusive or complex gateway, or a gateway marking two, throws rather than being dropped — a default that goes missing surfaces as a deadlock with no trace back to here.

  `buildFlowElement` takes the default flow id as an optional fourth argument, and `defaultFlows(elements, flows)` is exported for callers deriving the same mapping.

## 0.7.1

### Patch Changes

- c8ceaaa: FEEL conformance: 1,939 of the DMN TCK's 2,053 FEEL cases, up from 1,282

  The package was compared expression by expression against `@bpmn-io/feelin`, and then
  against the DMN TCK itself, which now runs from a dmn-tck checkout via
  `pnpm --filter @bpmnkit/feel tck` and weekly in CI.

  **This release changes what existing expressions evaluate to.** Where the package was
  wrong, it was usually wrong by answering confidently rather than by failing, so expect
  results to move:
  - String literals decode every escape FEEL defines. `"a\nb"` was the six characters
    `a`, `\`, `n`, `b` and is now a string with a newline in it. Only `\"` and `\\` were
    decoded before.
  - Named arguments bind by parameter name instead of by the order they were written, so
    `replace(replacement: "x", pattern: "b", input: "abc")` is `"axc"` rather than `"x"`.
    An argument name the built-in does not declare is now null.
  - `and` and `or` follow DMN's ternary logic: a non-boolean operand leaves the result
    unknown, so `true and 123` is null where it was true. Equality across two different
    types is null, so `false = 0` is null where it was false. A condition that used to
    come back true or false may now come back null, which an engine reads as not true.
  - Numeric built-ins no longer coerce their arguments, so `sqrt("4")` is null; `number()`
    is the way to convert. Calling a built-in with an argument count no signature accepts
    is null rather than quietly ignoring the extras.
  - `**` is left-associative, as FEEL specifies for every infix operator, so `2 ** 3 ** 2`
    is 64 rather than 512.
  - `date()` and `time()` reject values no calendar or clock has, and adding months clamps
    the day: `date("2020-01-31") + duration("P1M")` is 2020-02-29, not a February 31st.
  - `string(null)` is null rather than the text "null", `count(null)` is null, and
    `string()` renders lists and contexts.

  What the package could not do before, and now can: `in` takes a unary test
  (`1 in <= 10`, `10 in (1, < 5, >= 10)`); `is()` exists; context entries see the entries
  before them (`{a: 1, b: a + 1}`); `for`/`some`/`every` take a range domain
  (`for i in 1..3`), each binding's domain sees the bindings to its left, and the body sees
  the results so far as `partial`; a function-valued expression can be invoked
  (`{f: function(a) a}.f(1)`); a filter condition sees a context element's entries
  (`[{a: 1}, {a: 2}][a >= 2]`); time zones resolve to the offset they are on that day;
  and names are not limited to ASCII.

  Two additions to the API:
  - `parseExpression(input, { names })` and `parseUnaryTests(input, { names })` take the
    names in scope, so a variable called `total order amount` parses as one name rather
    than three. Without it, only multi-word built-in names are recognized, as before.
  - A `call-expr` AST node represents invoking a function-valued expression. Code that
    switches exhaustively over `FeelNode["kind"]` needs a case for it; `@bpmnkit/core`'s
    FEEL identifier extractor has one.

  The 114 TCK cases that remain are listed in the package's `tests/tck.test.ts` with the
  reason each is held back. The largest groups belong to the decision model rather than the
  expression language — typeRef coercion and external Java functions — followed by XPath
  regular expression features V8 does not have. Numbers are compared to a relative 1e-9:
  DMN specifies decimal arithmetic to 34 significant digits and this package computes in
  float64, which is a deliberate trade for its parse-and-evaluate speed.

- Updated dependencies [c8ceaaa]
  - @bpmnkit/feel@0.1.0

## 0.7.0

### Minor Changes

- e096585: Form component ids and layout rows are derived from the field, not drawn

  `FormBuilder` fills in a `layout` on every component it generates, but both the
  component id and the row inside that layout came from `generateId()` — a random
  draw, or a counter under `resetIdCounter()`. Neither is a function of the form,
  so rebuilding an unchanged form produced a different file every time: every id
  and every row moved, and a diff of generated output showed everything changed
  while saying nothing about what actually did. The counter is no better for this,
  only quieter — it moves the moment a field is inserted, removed or reordered,
  renumbering every field after it.

  Both values now come from the component itself — a composite key of the enclosing
  scope, the component type and the field's own identity, hashed:

  ```
  identity      = the field key, or the text of a static block, or a group's label
  scope         = the enclosing form id — or the group's id, for nested children
  generated id  = stableToken("Field", [scope, type, identity])
  generated row = stableToken("Row", [scope, type, identity, "row"])
  ```

  A rerun is byte-identical and reordering two fields moves nothing but their
  order. `scope` keeps the same field key in two different forms — and in two
  different groups of one form — from colliding, and the `"row"` namespace keeps a
  component's row from ever equalling its id.

  The two `null`s in a layout now mean opposite things, and the new
  `FormLayoutInput` type documents the asymmetry where callers meet it:
  - `row: null` is **not set** and is replaced with a generated row. Renderers
    collapse every `row: null` field into one shared row, so `null` is not trusted
    here as an intentional value.
  - `columns: null` **is** intentional — the Camunda default of one field per row —
    and is preserved as given.

  A caller-supplied `id` or `layout` still wins, and a partial layout is completed
  rather than passed through half-built. `FormComponentBase.layout` stays optional,
  because a parsed legacy form genuinely has none.

  `stableToken(prefix, segments)` and `compositeKey(segments)` are exported for
  anywhere else a deterministic id or grouping token is needed: derive it from the
  entity's stable identity plus a distinguishing namespace, never from an array
  index, insertion order or a random source.

## 0.6.0

### Minor Changes

- 780e39d: The operations API rejects the wrong document instead of half-running on it

  `applyOperations(diagram, ops)` is typed for a `CompactDiagram` and checked
  nothing at runtime, so passing raw BPMN XML — the easy mistake, since
  `Bpmn.parse()` next door takes exactly that — behaved two different ways
  depending on the op list. With operations it threw
  `TypeError: diagram.processes is not iterable`, naming a private field rather
  than the mistake. With an empty list it returned the input untouched, which
  reads as "the pipeline ran and preserved everything" when nothing ran at all —
  a preservation test written against it goes green and means nothing.

  Both document types are now checked at the boundary of every entry point that
  takes one — `applyOperations`, `expand`, `compactify`, `applyBpmnOperations`
  and `reconcileCompact` — and a wrong one throws a `TypeError` that names the
  function, what arrived, and the way in:

  ```
  applyOperations expects a CompactDiagram, received a string.
  Pass compactify(Bpmn.parse(xml)) if you have raw XML.
  ```

  A half-done conversion is named as such: handing `Bpmn.parse(xml)` to
  `applyOperations` says `received a BpmnDefinitions. Pass compactify(defs).`,
  and handing a compact projection to `applyBpmnOperations` says to pass the
  parsed model instead. Well-formed input is unaffected — the check reads
  `processes` and, per process, that `elements`/`flows` (or
  `flowElements`/`sequenceFlows`) are arrays.

## 0.5.0

### Minor Changes

- 53a9e25: Ad-hoc sub-process children are a set, not a chain — and documentation survives the operations API

  Two silent failures, both hit while authoring a Camunda 8 agentic-AI process through
  the SDK.
  - **`.adHocSubProcess()` no longer auto-connects its children.** It used to chain them
    like any other builder chain. BPMN defines an ad-hoc sub-process's children as an
    unordered set of independently-invocable activities, and Camunda 8's agentic runtime
    reads that structurally: a child _without_ an incoming flow is an LLM-invocable tool,
    a child _with_ one is part of an internal sub-flow and not a tool. Declaring three
    tools produced one tool plus a two-step sub-flow, in a file that lints clean and
    deploys. Sequential calls now emit no sequence flow, no `bpmn:incoming`/`bpmn:outgoing`
    and no `<bpmndi:BPMNEdge>`.

    **Breaking for anyone who relied on the chaining.** An internal sub-flow inside the
    container stays expressible with `.connectTo()`, which still creates a flow from the
    cursor.

  - **`compactify()`/`expand()` carry `<bpmn:documentation>`.** The compact model had no
    field for it, so the text left the document with no error and no warning — one
    `rename` op cost a file the documentation of every element in it, on the API whose
    purpose is surgical edits. It is now carried on every element type, nested ones
    included, and on the process itself. `{ op: "update", patch: { documentation } }`
    sets it, on the compact model and on the full one.

### Patch Changes

- 9d412da: Two silent drops in the builders: form component layout, and start event documentation
  - **`FormBuilder` defaults `layout` on every component.** The component builders set
    `layout` only when the caller passed one, so a form built without naming a layout on
    each field serialised with no `layout` attribute at all. Camunda's Desktop Modeler and
    the `form-js` importer read a missing `layout` as a legacy schema and backfill a
    `row`/`columns` pair when the form is opened — a freshly built form therefore came back
    dirty on first open, with a diff on every component and no content change behind it. It
    is now filled the way the component `id` already was: a generated `Row_…` when no row is
    given, `columns: null` when no span is, and the caller's own values untouched when they
    supply them. Each component lands in its own row, and a partial layout keeps its span
    while gaining a row. `GroupBuilder` does the same, so nested children and the group
    component itself are covered.
  - **`documentation` reaches a start event.** `ProcessBuilder.startEvent()` hand-builds its
    options literal so it has somewhere to put a webhook start event's `zeebe:properties`,
    and that literal listed `name` and `extensionElements` only. `ElementOptions.documentation`
    was accepted by the typed API and dropped before the model was built, with no error. It
    bit hardest on the one element bpmnkit's own optimizer asks callers to document — a
    caller who followed the `pattern/start-no-documentation` suggestion through the builder
    got the same warning back. Start events nested in sub-processes and event sub-processes
    forward their options whole and were never affected.

- 9d412da: Coordinated release of every published package

  `@bpmnkit/core` carries fixes that have been on `main` since the last release but never
  shipped — `compactify()`/`expand()` keeping `<bpmn:documentation>` through the operations
  API (#150) among them, which is still reported as reproducing because the newest artifact
  on npm predates the fix. Bumping every publishable package releases the workspace as one
  set, so no consumer resolves a core that a sibling package was never built against.

  Nothing here changes behaviour beyond what each package's own changesets describe.

- Updated dependencies [9d412da]
  - @bpmnkit/feel@0.0.21

## 0.4.0

### Minor Changes

- 8fdc6d4: Builder ids are derived from the model instead of generated at random, so
  rebuilding an unchanged process produces an unchanged file.
  - Sequence flows are `Flow_<source>_<target>`; root definitions are
    `Message_<name>`, `Error_<code>`, `Signal_<name>` and `Escalation_<code>`.
    A diff of a rebuilt document now shows only the edge that actually changed.
  - Flows sharing a source/target pair — branches converging on a join — take a
    discriminator from the branch name, or a hash of the condition when the branch
    is unnamed, so the order branches were declared in cannot swap two ids.
  - Continuing a parsed document keeps and reserves the ids it was handed, so a
    derived id cannot collide with one. A message two pools both declare is written
    to the collaboration once.
  - `ProcessBuilder` can declare root definitions with an id you choose:
    `.message(id, { name })`, `.error(id, { code, name? })`, `.signal(id, { name })`
    and `.escalation(id, { code, name? })`, for when a worker or a deployed process
    already refers to one by an id the builder does not get to pick. Events still
    name them by name or code, so the convenience API is unchanged. Declaring after
    an event has already created that definition throws, naming the id it resolved to.

## 0.3.0

### Minor Changes

- 1d2ec66: Writing a model back to a file is now an edit, not a rewrite.

  A visual editor serialises the whole model, so saving a diagram used to reformat the file to
  this toolkit's output and bury one change in a rewrite of everything. The new writers put the
  serialiser's _content_ into the file's own _bytes_: what the model changed changes, and
  nothing else does. Over sixteen real diagrams, renaming one element is **313 changed lines
  with a plain write and 32 with this one**, and opening a file and saving it unchanged is
  **0** — byte for byte.

  **XML — `preserveFormatting(original, updated, options)` and
  `preserveFormattingVerified(original, updated, read)`.** A span-annotated parse of both
  documents, a structural diff, and text edits spliced into the original. Indentation,
  attribute order, namespace prefixes, comments and processing instructions all survive.
  Attribute values are compared _decoded_, so `&#10;` is never rewritten as `&#xA;`; an
  inserted element is re-indented by depth to the siblings it lands among.

  The two strategies that pay off most are ones no generic XML tool may assume: keeping the
  file's own sibling order, and keeping an attribute the serialiser dropped as a schema
  default. Whether either is correct is a fact about a _schema_. So `preserveFormattingVerified`
  **tries and then checks** — it parses its own output with the caller's reader, compares it to
  a plain write, and falls back a rung when they disagree, with the plain write as the floor.
  That check is not ceremony: DMN rule order is the decision under hit policy `FIRST`, and it is
  what stops the sibling-order strategy silently undoing a deliberate reordering of rules.

  **JSON — `preserveJsonFormatting(original, updated)`.** The file's indentation, key order and
  trailing newline are kept, and numbers and strings are compared by _value_, so `1.0` is never
  rewritten as `1` nor `\u00e9` as `é`. It needs no strategies and no injected reader, because
  JSON answers generically what XML cannot: an object is an unordered collection of members and
  an array is an ordered sequence (RFC 8259), so key order is always kept, item order always
  followed, and deep equality under those rules is an exact statement of "this says what the
  update says". The patch checks itself against it.

  **Per format**, each supplying its own parser as the check:
  - `exportPreserving()` / `exportPreservingResult()` / `preserveBpmnFormatting()` for BPMN
  - `exportDmnPreserving()` / `preserveDmnFormatting()` for DMN
  - `exportFormPreserving()` / `preserveFormFormatting()` for `.form` files, which are JSON and
    were the worst case: `exportForm` writes `JSON.stringify(…, null, 2)` in its own key order,
    so a form indented with tabs came back with all 109 of its lines rewritten the first time
    anyone touched it. That, and the four-space and minified cases, are all **0** now, and
    relabelling one field changes **one line** whichever way the file is written.

  **Also exported**, for a caller that wants the layer underneath: `parseXmlSpans` /
  `parseJsonSpans` and their node types, and `escapeAttr` / `escapeText`. The XML parser now
  takes an optional `cursor` sink that reports source offsets, off by default so the hot parse
  path pays nothing for it.

  Every writer falls back to a plain write rather than guessing when the original will not parse
  or is a different document entirely, and reports which it did.

- 1d2ec66: Static analysis reaches the canvas, and stops accusing engine-neutral diagrams.

  `casen lint` has had five categories of rules for a while and none of them were visible while
  modelling. `@bpmnkit/plugins/lint` puts them on the diagram: a marker on every offending
  element (worst severity wins, so a task with an error and three warnings reads as an error), a
  control in the corner counting them, and clicking it steps through them one at a time. It
  re-lints after an edit, debounced, so typing a name does not re-run the analysis per keystroke.

  **`lintDiagram(defs, options)` in `@bpmnkit/core`** is the seam a host needs. Two things it adds
  over calling `optimize` directly, both about handing findings somewhere else:
  - The result is **serialisable**. An `OptimizationFinding` carries an `applyFix` function, so it
    cannot cross a `postMessage` or a JSON boundary; a `LintDiagnostic` says `fixable: true` and
    leaves the fix where it can still be called. It also names the diagram plane each finding is
    on, since a viewer shows one plane at a time.
  - The **rules match the model**. A diagram that names no `modeler:executionPlatform` is no longer
    judged against Camunda 8 deployability. This was measured, not assumed: on an engine-neutral
    model every other category either stays quiet or reports something structural that holds
    regardless, while `deploy` calls a plain service task an **error** for having no
    `zeebe:taskDefinition` — a demand its author never signed up for.

  **`casen lint` changes behaviour** to match: on a model with no execution platform it skips the
  `deploy`, `connector` and `agentic` categories and says why. `--profile deploy` forces them back
  on, since asking for the deploy gate is asking for those rules. Both surfaces ask
  `lintCategories` the same question rather than each keeping their own list.

- 1d2ec66: Visual BPMN diff — a diagram diff, not a model diff.

  `diffDiagram(before, after)` joins `diffSemantics` in `@bpmnkit/core`. The semantic half
  excludes diagram interchange by design, so a task somebody dragged reads there as no change at
  all; `diffDiagram` adds the layout half back as its own `moved` category, computed from DI
  (bounds, waypoints, label placement, and flags such as collapsed/expanded). An element that
  both changed and moved is reported as changed. The result covers only elements carrying DI on
  one side or the other — a changed `targetNamespace` has nothing to draw — and carries a
  per-plane breakdown, since a viewer shows one plane at a time and a change inside a collapsed
  sub-process is otherwise invisible.

  `@bpmnkit/plugins/diff` renders it: `createBpmnDiff()` returns a pair of canvas plugins, one
  per version. Install them on two canvases and every element is marked on the side that can
  show it, a legend counts each category and names how many differences sit on a plane the
  canvas is not currently showing, and panning or zooming either canvas moves the other.

  `casen diff bpmn <before> <after>` reports the same thing in a terminal, naming elements rather
  than printing bare ids, with `--format json`, `--ascii`, and `--exit-code` to gate a pipeline.

### Patch Changes

- 1d2ec66: The DMN preserving write now preserves the file.

  `exportDmnPreserving` shipped with the first cut of the preserving writer and did not deliver
  what it claimed. Measured on two real Camunda decisions — a risk score and a loan eligibility
  table, each with a `dmndi:DMNDI` diagram section — a save that changed nothing came back with
  **six and eighteen lines rewritten**, whichever way the file was indented. Both are **0** now,
  and editing a single rule changes **two** lines instead of between 12 and 90.

  Two defects, neither of which the existing tests could see, because they used a hand-written
  decision with no diagram section and one hit policy:
  - **`preserveFormatting` refused to pair an element carrying an `id` in the file and none in
    the update.** The rule was there to stop a deliberate _move_ being undone, and it was too
    broad: two elements can only have been matched by id in the first place if they both carry
    one, so one side lacking an id means there is no move to preserve — it is simply the
    everyday case where the model does not hold an id the file does. DMN is exactly that case:
    `DMNDiagram` and `DMNShape` are named in the file and not in the model, so a decision's
    entire `DMNDI` block was deleted and written out again on every save. Narrowed to "leave the
    pair alone only when _both_ sides have an id".
  - **`serializeDmn` dropped `hitPolicy="UNIQUE"` as the schema default while `parseDmn` read
    it**, so `parse(export(m))` no longer equalled `m`. A preserving write checks itself against
    exactly that comparison before it uses anything it kept, so one omitted attribute cost the
    file _every_ other thing the write was preserving. `hitPolicy` is now written whenever the
    model has one. This is the only change visible to a caller that does not use the preserving
    writer: `serializeDmn` emits an attribute on `decisionTable` that it previously left out,
    and the value is the one the model already carried.

  BPMN was re-measured with the narrowed pairing rule in place: no regression.

- 1d2ec66: Keyboard navigation, go-to-reference, and a namespace the writer was forgetting.

  **`@bpmnkit/plugins/flow-navigation`** — Tab follows a sequence flow out, Shift+Tab follows it
  back, and at a fan-out Tab picks between the outgoing flows rather than guessing. Enter follows
  the selected flow or drills into a collapsed sub-process; `u` drills back out. The canvas binds
  Tab itself, to document order, so this intercepts in the capture phase and only stops the event
  when it has somewhere to go — a dead end still falls through rather than trapping the user.

  **`@bpmnkit/plugins/model-navigation`** — jump from a Call Activity to its process, a Business
  Rule Task to its decision, a User Task to its form. The plugin reads what an element points at;
  an injected `ReferencePort` decides whether that resolves and what opening it means, so the
  same plugin serves the studio, a drop and an editor extension without knowing what a file is.
  Availability is optimistic and then corrected, and a resolve that lands after the diagram
  changed is discarded rather than applied.

  **`CanvasApi` gains `getPlanes()` and `showPlane()`.** `BpmnCanvas` had both; plugins could not
  reach them, so no plugin could drill into a sub-process.

  **A serializer fix, found while verifying that an engine-neutral model stays engine-neutral.**
  The writer emitted only the namespaces a model was parsed with, so giving a neutral diagram a
  `zeebe:taskDefinition` — which is what applying a connector template does — exported a prefix
  bound to nothing. That document is not namespace-well-formed and a conforming reader may reject
  it. Extension prefixes the document uses are now declared, and one the model already bound
  anywhere — including on a nested element — is left alone. Scoped to extension namespaces on
  purpose: the structural ones the serializer emits itself are a separate gap, recorded on the
  roadmap, because repairing them here would change the model a round trip produces.

  The invariant itself held and is now covered: opening a neutral model and writing it back never
  stamps `modeler:executionPlatform` on it, and a model that does name an engine keeps it verbatim.

## 0.2.0

### Minor Changes

- 00a65f5: Full-fidelity BPMN round-trip and a model layer measured against the moddle descriptors.

  `Bpmn.parse()` → `Bpmn.export()` previously lost data on 11 of 12 real Camunda 8 blueprints,
  including `zeebe:subscription` correlation keys — a silent corruption of message correlation.
  The model now covers what it dropped, and anything it still does not name survives as
  unmodelled content instead of disappearing.
  - **Round-trip fidelity**: `bpmn:category`/`categoryValue`, data input/output associations,
    process-level documentation and other previously dropped constructs are preserved. A
    round-trip corpus test and a descriptor coverage gate (`check:descriptors`) fail on any type
    or property the model starts dropping again.
  - **`Bpmn.continueProcess(definitions, processId)`**: extend a parsed model in place. Other
    processes, the collaboration, lanes, diagram interchange and unmodelled content survive —
    the input is not mutated.
  - **`applyBpmnOperations(definitions, operations, options)`** and **`reconcileCompact()`**:
    apply edits to the full model rather than to the lossy compact projection, and report
    operations that were skipped instead of dropping them in silence.
  - **`@bpmnkit/core/node` subpath**: `writeBpmn()` writes a file and reads it back to verify it,
    throwing `WriteError`/`WriteVerificationError`. The root entry point stays free of `node:`
    builtins, so it keeps working in browsers, workers and edge runtimes.
  - **`semanticHash()`, `projectSemantics()`, `diffSemantics()`, `sha256Hex()`**: compare models
    by meaning, so a moved shape no longer reads as a changed process.
  - **Zeebe placement**: `ensureZeebeExtension()`, `assertZeebePlacement()`,
    `isZeebePlacementAllowed()` and the generated `ZEEBE_PLACEMENT` table refuse extensions on
    elements that cannot carry them, with `ZeebePlacementError`.
  - **`DiagramBuilder` collaborations**: pooled diagrams can now be built, not only parsed —
    participants, message flows and lanes.
  - **`BuildOptions.explicitJoins`**: refuse inferred join gateways and name the ones that would
    have been added. `strict` keeps working and is deprecated in its favour.

## 0.1.2

### Patch Changes

- 9cd1942: Improvements around AI integration
- Updated dependencies [9cd1942]
  - @bpmnkit/feel@0.0.20

## 0.1.1

### Patch Changes

- c8f04ae: Improved rendering

## 0.1.0

### Minor Changes

- b90111f: Replaced the Sugiyama/block-tree auto-layout pipeline with a grid-based layout engine.
  - **New grid layout engine**: `applyAutoLayout`/`Bpmn.autoLayout()` now place flow nodes on a fixed-cell grid (150×140) instead of layered Sugiyama columns, with a Manhattan-style router for orthogonal edges. Output geometry changes for existing diagrams, but the public API (`Bpmn.autoLayout(xml)`, `applyAutoLayout(defs)`) is unchanged.
  - **Message-flow routing** (new capability): `applyAutoLayout` now emits DI for `messageFlow` elements in collaborations, docking on the nearest edge between source/target shapes (flow nodes or pools) with a straight or orthogonal 4-point route.
  - **DI completeness checker** (new capability): `checkDiCompleteness(defs)` is now exported — walks a `BpmnDefinitions` tree and reports any flow node, sequence flow, text annotation, association, participant, or message flow missing a corresponding DI shape/edge.
  - **Text-annotation packing improvements**: annotations are now packed above/below the content bounding box with overlap and crossing avoidance, replacing the previous local-bounds heuristic.
  - **Export removals**: `buildBlockTree`, `applyBlockLayout`, `routeEdgeAstar`, and `assignGridRows` are no longer exported from `@bpmnkit/core` — they were internals of the removed Sugiyama/block-tree pipeline with no external replacement (the grid engine's equivalents are not part of the public API).
  - **Fix**: `exportSvg` rendered pool/lane background rectangles after (on top of) their child shapes, making collaboration diagrams render with blank pool interiors. Pool/lane backgrounds now render first.

### Patch Changes

- b90111f: Improved Layouting

## 0.0.27

### Patch Changes

- 5ea5318: Improved Layouting

## 0.0.26

### Patch Changes

- c93b45d: Minor fixes
- c93b45d: Several improvements and bugfixes.

## 0.0.25

### Patch Changes

- 7916980: Fix illegal BPMN

## 0.0.24

### Patch Changes

- e9ac598: SDK improvements
- dcf850a: Improvements
- d6d1860: Several bugfixes and feature implementations
- Updated dependencies [dcf850a]
- Updated dependencies [d6d1860]
  - @bpmnkit/feel@0.0.19

## 0.0.23

### Patch Changes

- [#97](https://github.com/bpmnkit/monorepo/pull/97) [`c9aa98d`](https://github.com/bpmnkit/monorepo/commit/c9aa98d6430ec2022278631dae7c281aae9ae499) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Improved Autolayout

- [#95](https://github.com/bpmnkit/monorepo/pull/95) [`5897d0f`](https://github.com/bpmnkit/monorepo/commit/5897d0f77a9d29dc7e88c5123f467686ff6e1960) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Improve auto-layout

## 0.0.22

### Patch Changes

- [#89](https://github.com/bpmnkit/monorepo/pull/89) [`d576e97`](https://github.com/bpmnkit/monorepo/commit/d576e97736b9056c7e6c8cbac585957dc4cd297c) Thanks [@urbanisierung](https://github.com/urbanisierung)! - docs

- Updated dependencies [[`d576e97`](https://github.com/bpmnkit/monorepo/commit/d576e97736b9056c7e6c8cbac585957dc4cd297c)]:
  - @bpmnkit/feel@0.0.18

## 0.0.21

### Patch Changes

- [#81](https://github.com/bpmnkit/monorepo/pull/81) [`d79affd`](https://github.com/bpmnkit/monorepo/commit/d79affda9b61f5edc400e00b23c54ab037f9ce40) Thanks [@urbanisierung](https://github.com/urbanisierung)! - AI preparation

- Updated dependencies [[`d79affd`](https://github.com/bpmnkit/monorepo/commit/d79affda9b61f5edc400e00b23c54ab037f9ce40)]:
  - @bpmnkit/feel@0.0.17

## 0.0.20

### Patch Changes

- [`802e1dd`](https://github.com/bpmnkit/monorepo/commit/802e1dde53dfda07371e6a83dcf0e05e2650d0a2) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Minor fixes.

- Updated dependencies [[`802e1dd`](https://github.com/bpmnkit/monorepo/commit/802e1dde53dfda07371e6a83dcf0e05e2650d0a2)]:
  - @bpmnkit/feel@0.0.16

## 0.0.19

### Patch Changes

- [#76](https://github.com/bpmnkit/monorepo/pull/76) [`8d1a978`](https://github.com/bpmnkit/monorepo/commit/8d1a978e0b8c321106d95226134cbba6433ab4af) Thanks [@urbanisierung](https://github.com/urbanisierung)! - AI preparation

- Updated dependencies [[`8d1a978`](https://github.com/bpmnkit/monorepo/commit/8d1a978e0b8c321106d95226134cbba6433ab4af)]:
  - @bpmnkit/feel@0.0.15

## 0.0.18

### Patch Changes

- [#74](https://github.com/bpmnkit/monorepo/pull/74) [`e356b98`](https://github.com/bpmnkit/monorepo/commit/e356b98a6b281f825e757cb6e480e50369789d08) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Test suites, simulation mode, improved reebe-wasm

- Updated dependencies [[`e356b98`](https://github.com/bpmnkit/monorepo/commit/e356b98a6b281f825e757cb6e480e50369789d08)]:
  - @bpmnkit/feel@0.0.14

## 0.0.17

### Patch Changes

- [#70](https://github.com/bpmnkit/monorepo/pull/70) [`3f3b8f7`](https://github.com/bpmnkit/monorepo/commit/3f3b8f777cfb192582452757d86dc53b3de8059d) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Input Validation

## 0.0.16

### Patch Changes

- [#66](https://github.com/bpmnkit/monorepo/pull/66) [`270078c`](https://github.com/bpmnkit/monorepo/commit/270078c52fce2c2a567fa1b4b9d6de8001c6f18e) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Improved AI capabilities.

## 0.0.15

### Patch Changes

- [#58](https://github.com/bpmnkit/monorepo/pull/58) [`4953231`](https://github.com/bpmnkit/monorepo/commit/49532315a01c884d2a50375e6ea0148d6e294034) Thanks [@urbanisierung](https://github.com/urbanisierung)! - UX improvements

## 0.0.14

### Patch Changes

- [#53](https://github.com/bpmnkit/monorepo/pull/53) [`e9c16e0`](https://github.com/bpmnkit/monorepo/commit/e9c16e0e8f1d786feb10293a8abb2489846402db) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Introduction of CLI plugins, support for more services.

## 0.0.13

### Patch Changes

- [#49](https://github.com/bpmnkit/monorepo/pull/49) [`7918d12`](https://github.com/bpmnkit/monorepo/commit/7918d120740b85a2c4a363ff7dd9605d4f0f8a0d) Thanks [@urbanisierung](https://github.com/urbanisierung)! - AI in CLI, improved AI search in Operate, improved ASCII rendering

## 0.0.12

### Patch Changes

- [#47](https://github.com/bpmnkit/monorepo/pull/47) [`89e73af`](https://github.com/bpmnkit/monorepo/commit/89e73af16532adb580a338eb8e4996d29b361283) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Design, AI, OpenAPI

## 0.0.11

### Patch Changes

- [#44](https://github.com/bpmnkit/monorepo/pull/44) [`da36cc5`](https://github.com/bpmnkit/monorepo/commit/da36cc54f36abaf0bebd686d4996d516037fd36b) Thanks [@urbanisierung](https://github.com/urbanisierung)! - New logo

## 0.0.10

### Patch Changes

- [#42](https://github.com/bpmnkit/monorepo/pull/42) [`adb60ed`](https://github.com/bpmnkit/monorepo/commit/adb60ed90f675b3565edb7d82d937acce518c837) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Proper README

## 0.0.9

### Patch Changes

- [#39](https://github.com/bpmnkit/monorepo/pull/39) [`0b7e74b`](https://github.com/bpmnkit/monorepo/commit/0b7e74ba66e35ef5361ac35dccf695f4f0671d6a) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Renamed from @bpmn-sdk/_ to @bpmnkit/_. Update your imports.

## 0.0.8

### Patch Changes

- [#34](https://github.com/bpmnkit/monorepo/pull/34) [`a918a93`](https://github.com/bpmnkit/monorepo/commit/a918a93d3d57f69c93c963da1b2710a3467a1b19) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Design changes

## 0.0.7

### Patch Changes

- [#32](https://github.com/bpmnkit/monorepo/pull/32) [`1120205`](https://github.com/bpmnkit/monorepo/commit/11202057baaf25f9a29c9a3a90b1f1f1fc002b64) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Operate and CLI improvements

## 0.0.6

### Patch Changes

- [#30](https://github.com/bpmnkit/monorepo/pull/30) [`42ddd02`](https://github.com/bpmnkit/monorepo/commit/42ddd0255759ce35a14533cbc7667542ba9dac2e) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Operate, CLI, api

## 0.0.5

### Patch Changes

- [#28](https://github.com/bpmnkit/monorepo/pull/28) [`42455c0`](https://github.com/bpmnkit/monorepo/commit/42455c00033f3526a5cffdd0f68b973a5d556fec) Thanks [@urbanisierung](https://github.com/urbanisierung)! - SDK improvements, operate, editor UX improvements

## 0.0.4

### Patch Changes

- [#26](https://github.com/bpmnkit/monorepo/pull/26) [`454f119`](https://github.com/bpmnkit/monorepo/commit/454f1192d919ad0397f2e1d2f24de5acb1a38156) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Docs, Logo, AI improvements

## 0.0.3

### Patch Changes

- [`ee1610b`](https://github.com/bpmnkit/monorepo/commit/ee1610b2c310e8ae9e063632a53479656309920a) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Fix package.json

## 0.0.2

### Patch Changes

- [#22](https://github.com/bpmnkit/monorepo/pull/22) [`7470bd9`](https://github.com/bpmnkit/monorepo/commit/7470bd92c37b13ab9895a784ae667e933aa4b072) Thanks [@urbanisierung](https://github.com/urbanisierung)! - First ready features.
