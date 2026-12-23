/**
 * @packageDocumentation
 * BPMN 2.0, DMN and Camunda Form SDK. **Agents: read
 * `node_modules/@bpmnkit/core/AGENTS.md`, then the one card for your type
 * (`agent-cards/bpmn.md`, `dmn.md` or `form.md`, ~1k tokens each) instead of the README.**
 */
export {
	BpmnSdkError,
	ParseError,
	ValidationError,
	WriteError,
	WriteVerificationError,
	DeployabilityError,
} from "./errors.js"
export type { ErrorCode } from "./errors.js"
export {
	isBpmnActivity,
	isBpmnAdHocSubProcess,
	isBpmnBoundaryEvent,
	isBpmnBusinessRuleTask,
	isBpmnCallActivity,
	isBpmnComplexGateway,
	isBpmnDataObject,
	isBpmnDataObjectReference,
	isBpmnDataStoreReference,
	isBpmnEndEvent,
	isBpmnEvent,
	isBpmnEventBasedGateway,
	isBpmnEventSubProcess,
	isBpmnExclusiveGateway,
	isBpmnGateway,
	isBpmnInclusiveGateway,
	isBpmnIntermediateCatchEvent,
	isBpmnIntermediateThrowEvent,
	isBpmnManualTask,
	isBpmnParallelGateway,
	isBpmnReceiveTask,
	isBpmnScriptTask,
	isBpmnSendTask,
	isBpmnServiceTask,
	isBpmnStartEvent,
	isBpmnSubProcess,
	isBpmnTask,
	isBpmnTransaction,
	isBpmnUserTask,
} from "./bpmn/type-guards.js"
export {
	findElement,
	findElementInProcess,
	findProcess,
	findSequenceFlow,
	getAllElements,
	getElementType,
	getZeebeExtensions,
} from "./bpmn/utils.js"
export { Bpmn, SAMPLE_BPMN_XML } from "./bpmn/index.js"
export type { ExportOptions } from "./bpmn/index.js"
export { stripCamunda8 } from "./bpmn/strip-camunda8.js"
export type { DroppedCamunda8Item, StripCamunda8Result } from "./bpmn/strip-camunda8.js"
export { applyAutoLayout } from "./bpmn/auto-layout.js"
export { placeNewShapes } from "./bpmn/place-new-shapes.js"
export { makeRoom } from "./bpmn/make-room.js"
export type { MakeRoomResult } from "./bpmn/make-room.js"
export type { PlaceNewShapesOptions, PlaceNewShapesResult } from "./bpmn/place-new-shapes.js"
export { diffSemantics, projectSemantics, semanticHash } from "./bpmn/semantic-hash.js"
export type { JsonValue, SemanticDiff, SemanticProjection } from "./bpmn/semantic-hash.js"
export { extractProcessContract, generateProcessTypes } from "./bpmn/process-types.js"
export type {
	CodeContract,
	ContractElementRef,
	ContractHeader,
	ContractVariable,
	JobContract,
	MessageContract,
	ProcessContract,
	ProcessTypesOptions,
} from "./bpmn/process-types.js"
export {
	isDeployable,
	validateDeployable,
	validateDeployableXml,
} from "./bpmn/zeebe-validate/index.js"
export type {
	ValidateDeployableOptions,
	ZeebeLimits,
	ZeebeResolver,
} from "./bpmn/zeebe-validate/index.js"
export { assertDeployable, assertDeployableXml, PLACEHOLDERS } from "./bpmn/zeebe-validate/gate.js"
export type {
	AssertDeployableOptions,
	DeployableResult,
	PlaceholderField,
	PlaceholderFill,
} from "./bpmn/zeebe-validate/gate.js"
export {
	ZEEBE_LATEST_VERSION,
	ZEEBE_RULES,
	ZEEBE_VERIFIED_VERSION,
} from "./generated/zeebe-rules.js"
export type { ZeebeRuleMeta, ZeebeRuleName } from "./generated/zeebe-rules.js"
export { detectExecutionPlatform, lintCategories, lintDiagram } from "./bpmn/lint.js"
export type {
	DetectedPlatform,
	ExecutionPlatform,
	LintDiagnostic,
	LintOptions,
	LintReport,
} from "./bpmn/lint.js"
export {
	BPMNLINT_RULE_MAP,
	applyBpmnlintConfig,
	bpmnlintRuleForFinding,
	normalizeBpmnlintRuleName,
	parseBpmnlintConfig,
	resolveBpmnlintConfig,
} from "./bpmn/bpmnlint.js"
export type {
	ApplyBpmnlintOptions,
	BpmnlintApplication,
	BpmnlintConfig,
	BpmnlintMatch,
	BpmnlintRuleMapping,
	BpmnlintRuleSetting,
	BpmnlintRuleValue,
	BpmnlintSeverity,
	ResolvedBpmnlintConfig,
	UnsupportedBpmnlintRule,
} from "./bpmn/bpmnlint.js"
export {
	analyzeCamundaCompat,
	applyCamundaCompatConfig,
	isCamundaCompatFinding,
	normalizeCamundaVersion,
	splitCamundaCompatConfig,
} from "./bpmn/camunda-compat.js"
export type { CamundaCompatConfig } from "./bpmn/camunda-compat.js"
export {
	CAMUNDA_COMPAT_PLUGIN_VERSION,
	CAMUNDA_COMPAT_RULES,
	CAMUNDA_COMPAT_VERSIONS,
} from "./bpmn/camunda-compat-data.js"
export type {
	CamundaCompatCoverage,
	CamundaCompatRule,
	CamundaCompatVersion,
} from "./bpmn/camunda-compat-data.js"
export { diffDiagram } from "./bpmn/diagram-diff.js"
export { diffBpmn } from "./bpmn/bpmn-diff.js"
export { diffToSvg, renderDiffHtml } from "./bpmn/diff-html.js"
export type { DiffHtmlOptions } from "./bpmn/diff-html.js"
export type {
	BpmnChangeKind,
	BpmnDiff,
	BpmnDiffSummary,
	BpmnElementChange,
	BpmnFieldChange,
	BpmnGeometry,
} from "./bpmn/bpmn-diff.js"
export {
	exportPreserving,
	exportPreservingResult,
	preserveBpmnFormatting,
} from "./bpmn/preserving-writer.js"
export type { PreservingWriteResult } from "./bpmn/preserving-writer.js"
export { exportDmnPreserving, preserveDmnFormatting } from "./dmn/preserving-writer.js"
export type {
	BpmnDiffCategory,
	BpmnDiffPlaneSummary,
	BpmnDiffResult,
} from "./bpmn/diagram-diff.js"
export { sha256Hex } from "./bpmn/sha256.js"
export { compositeKey, stableToken } from "./types/stable-key.js"
export { checkDiCompleteness } from "./bpmn/di-check.js"
export type { DiCompleteness } from "./bpmn/di-check.js"
export { planeForElement, listPlaneElementIds } from "./bpmn/di-planes.js"
export { DiagramBuilder, ProcessBuilder } from "./bpmn/bpmn-builder.js"
export {
	allLanes,
	assignLane,
	collaborationProblems,
	laneForNewNode,
	laneOf,
	laneProblems,
	leafLanes,
	messageEndProblem,
	pinPrimaryProcess,
	primaryProcess,
} from "./bpmn/swimlanes.js"
export type {
	BranchBuilder,
	BuildOptions,
	BuildGateOptions,
	SendTaskOptions,
	DeclaredLaneOptions,
	LaneOptions,
	MessageFlowOptions,
	ParticipantOptions,
	DiagramMessageOptions,
	SubProcessContentBuilder,
	ServiceTaskOptions,
	ScriptTaskOptions,
	UserTaskOptions,
	CallActivityOptions,
	BusinessRuleTaskOptions,
	ElementOptions,
	GatewayOptions,
	MultiInstanceOptions,
	SubProcessOptions,
	StartEventOptions,
	IntermediateCatchEventOptions,
	IntermediateThrowEventOptions,
	EndEventOptions,
	BoundaryEventOptions,
	ConditionVariableEvent,
	AdHocSubProcessOptions,
	AnnotateOptions,
} from "./bpmn/bpmn-builder.js"
export type {
	BpmnDefinitions,
	BpmnProcess,
	BpmnFlowNode,
	BpmnFlowElement,
	BpmnSequenceFlow,
	BpmnBoundaryEvent,
	BpmnElementType,
	BpmnStartEvent,
	BpmnEndEvent,
	BpmnIntermediateCatchEvent,
	BpmnIntermediateThrowEvent,
	BpmnTask,
	BpmnServiceTask,
	BpmnScriptTask,
	BpmnUserTask,
	BpmnSendTask,
	BpmnReceiveTask,
	BpmnBusinessRuleTask,
	BpmnManualTask,
	BpmnCallActivity,
	BpmnSubProcess,
	BpmnAdHocSubProcess,
	BpmnEventSubProcess,
	BpmnTransaction,
	BpmnExclusiveGateway,
	BpmnParallelGateway,
	BpmnInclusiveGateway,
	BpmnEventBasedGateway,
	BpmnComplexGateway,
	BpmnCollaboration,
	BpmnParticipant,
	BpmnMessageFlow,
	BpmnLane,
	BpmnLaneSet,
	BpmnError,
	BpmnEscalation,
	BpmnMessage,
	BpmnSignal,
	BpmnTextAnnotation,
	BpmnAssociation,
	BpmnGroup,
	BpmnDataObject,
	BpmnDataObjectReference,
	BpmnDataStoreReference,
	BpmnConditionExpression,
	BpmnEventDefinition,
	BpmnTimerEventDefinition,
	BpmnErrorEventDefinition,
	BpmnEscalationEventDefinition,
	BpmnMessageEventDefinition,
	BpmnSignalEventDefinition,
	BpmnConditionalEventDefinition,
	BpmnLinkEventDefinition,
	BpmnCancelEventDefinition,
	BpmnTerminateEventDefinition,
	BpmnCompensateEventDefinition,
	BpmnMultiInstanceLoopCharacteristics,
	BpmnDiagram,
	BpmnDiPlane,
	BpmnDiShape,
	BpmnDiEdge,
	BpmnDiLabel,
	BpmnBounds,
	BpmnWaypoint,
} from "./bpmn/bpmn-model.js"
export type {
	RestConnectorConfig,
	RestAuthentication,
	HttpMethod,
} from "./bpmn/rest-connector.js"
export type {
	ZeebeExtensions,
	ZeebeTaskDefinition,
	ZeebeIoMapping,
	ZeebeIoMappingEntry,
	ZeebeTaskHeaders,
	ZeebeTaskHeaderEntry,
	ZeebeProperties,
	ZeebePropertyEntry,
	ZeebeFormDefinition,
	ZeebeCalledDecision,
	ZeebeLinkedResource,
	ZeebeCalledElement,
	ZeebeAssignmentDefinition,
	ZeebeTaskSchedule,
	ZeebePriorityDefinition,
	ZeebeSubscription,
	ZeebeAgentDefinition,
} from "./bpmn/zeebe-extensions.js"
export {
	assertZeebePlacement,
	bpmnElementName,
	ensureZeebeExtension,
	isZeebePlacementAllowed,
	ZeebePlacementError,
	zeebeExtensionsToXmlElements,
} from "./bpmn/zeebe-extensions.js"
export { ZEEBE_PLACEMENT } from "./bpmn/zeebe-placement.js"
export {
	buildAiAgentSubProcess,
	AI_AGENT_JOB_WORKER_TASK_TYPE,
	AI_AGENT_DEFAULT_OUTPUT_ELEMENT,
} from "./bpmn/agentic.js"
export type {
	AiAgentOptions,
	AiAgentModelConfig,
	AiAgentToolSpec,
	AiAgentToolParam,
	AiAgentToolParamType,
	AiAgentBuild,
} from "./bpmn/agentic.js"
export { Dmn, drgId, layoutDmn, benchmarkDmnLayout, compactifyDmn, expandDmn } from "./dmn/index.js"
export type {
	DmnBenchmarkResult,
	DmnElementPosition,
	CompactDmn,
	CompactDmnDecision,
	CompactDmnInput,
	CompactDmnOutput,
	CompactDmnRule,
} from "./dmn/index.js"
export { Form, compactifyForm, expandForm } from "./form/index.js"
export { lintForm } from "./form/lint.js"
export { attachUserTaskForms, parseFormFields } from "./form/user-task-forms.js"
export type { UserTaskFormsOptions, UserTaskFormsResult } from "./form/user-task-forms.js"
export { lintDmn } from "./dmn/lint.js"
export type { CheckFinding, CheckSeverity } from "./check-finding.js"
export type { CompactForm, CompactFormField } from "./form/index.js"
export { FormBuilder, GroupBuilder } from "./form/form-builder.js"
export type {
	TextFieldOptions,
	SelectOptions,
	RadioOptions,
	CheckboxOptions,
	ChecklistOptions,
	GroupOptions,
	NumberOptions,
	DatetimeOptions,
	TaglistOptions,
	ButtonOptions,
	DynamicListOptions,
	IframeOptions,
	ImageOptions,
	TableOptions,
	HtmlOptions,
	SeparatorOptions,
	SpacerOptions,
	ExpressionOptions,
	FilepickerOptions,
	DocumentPreviewOptions,
} from "./form/form-builder.js"
export type {
	FormComponent,
	FormCheckboxComponent,
	FormChecklistComponent,
	FormDefinition,
	FormExporter,
	FormGroupComponent,
	FormConditional,
	FormLayout,
	FormLayoutInput,
	FormRadioComponent,
	FormSelectComponent,
	FormTextAreaComponent,
	FormTextComponent,
	FormTextFieldComponent,
	FormValidation,
	FormValueOption,
	FormNumberComponent,
	FormDatetimeComponent,
	FormButtonComponent,
	FormTaglistComponent,
	FormTableComponent,
	FormImageComponent,
	FormDynamicListComponent,
	FormIframeComponent,
	FormSeparatorComponent,
	FormSpacerComponent,
	FormDocumentPreviewComponent,
	FormHtmlComponent,
	FormExpressionComponent,
	FormFilepickerComponent,
	FormUnknownComponent,
} from "./form/form-model.js"
export type {
	DecisionHandle,
	DrdBuilder,
	DrdDecisionOptions,
	DrgId,
	DrgRef,
	InputDataHandle,
} from "./dmn/drd-builder.js"
export type {
	DecisionTableBuilder,
	InputOptions,
	OutputOptions,
	RuleOptions,
} from "./dmn/dmn-builder.js"
export type {
	DmnDefinitions,
	DmnDecision,
	DmnDecisionTable,
	DmnInput,
	DmnOutput,
	DmnRule,
	DmnInputEntry,
	DmnOutputEntry,
	DmnDiagram,
	DmnDiagramShape,
	DmnDiagramEdge,
	DmnWaypoint,
	DmnTypeRef,
	DmnAggregation,
	HitPolicy,
	DmnInformationRequirement,
	DmnKnowledgeRequirement,
	DmnAuthorityRequirement,
	DmnInputData,
	DmnKnowledgeSource,
	DmnLiteralExpression,
	DmnBusinessKnowledgeModel,
	DmnTextAnnotation,
	DmnAssociation,
} from "./dmn/dmn-model.js"
export type { XmlElement } from "./types/xml-element.js"
export { generateId, resetIdCounter } from "./types/id-generator.js"
export {
	parseXml,
	parseXmlSpans,
	preserveFormatting,
	preserveFormattingVerified,
	serializeXml,
} from "./xml/index.js"
export type {
	PreserveOptions,
	SiblingOrder,
	SpannedAttribute,
	SpannedElement,
	VerifiedPreserve,
} from "./xml/index.js"
export { parseJsonSpans, preserveJsonFormatting } from "./json/index.js"
export { exportFormPreserving, preserveFormFormatting } from "./form/preserving-writer.js"
export type { JsonKind, JsonMember, JsonNode, PreservedJson } from "./json/index.js"
export { readDiColor, writeDiColor, isPlainColor, BIOC_NS, COLOR_NS } from "./bpmn/di-color.js"
export type { DiColor } from "./bpmn/di-color.js"
export { collectLabelStyles, labelFontCss, resolveLabelFont } from "./bpmn/label-style.js"
export type { BpmnLabelFont, LabelFontCss } from "./bpmn/label-style.js"
export { optimize, USER_TASK_FORM_RULE } from "./bpmn/optimize/index.js"
export { renderStoryHtml } from "./bpmn/story.js"
export type { StoryRenderOptions } from "./bpmn/story.js"
export { analyzeVariableFlow, extractFeelIdentifiers } from "./bpmn/optimize/variable-flow.js"
export type {
	OptimizationReport,
	OptimizationFinding,
	OptimizationSeverity,
	OptimizationCategory,
	ApplyFixResult,
	OptimizeOptions,
} from "./bpmn/optimize/types.js"
export { layoutProcess, layoutFlowNodes } from "./layout/index.js"
export type { LayoutEngine } from "./layout/index.js"
export {
	benchmarkLayout,
	compareLayouts,
	formatBenchmarkResult,
	generateAutoLayout,
	parseReferenceLayout,
} from "./layout/index.js"
export type {
	BenchmarkResult,
	BoundingBox,
	ElementComparison,
	ElementPosition,
	FlowOrderViolation,
} from "./layout/index.js"
export type {
	Bounds,
	GridHint,
	LayoutEdge,
	LayoutHints,
	LayoutNode,
	LayoutResult,
	Waypoint,
} from "./layout/index.js"
export { ELEMENT_SIZES, GRID_CELL_HEIGHT, GRID_CELL_WIDTH } from "./layout/index.js"
export { compactify, expand } from "./bpmn/compact.js"
export { createCompactStream } from "./bpmn/compact-stream.js"
export type { CompactStream, CompactStreamOptions } from "./bpmn/compact-stream.js"
export {
	MESSAGE_LINE,
	POOL_LINE,
	PROCESS_TEXT_GUIDE,
	conditionOrLabel,
	createProcessTextStream,
	nameFromId,
	parseProcessText,
} from "./bpmn/process-text.js"
export type {
	ProcessTextProblem,
	ProcessTextQuestion,
	ProcessTextResult,
	ProcessTextStream,
	ConnectorRef,
} from "./bpmn/process-text.js"
export { parseConnectorLine } from "./bpmn/connector-line.js"
export type { ConnectorLine } from "./bpmn/connector-line.js"
export { PROCESS_DELTA_GUIDE, parseProcessDelta } from "./bpmn/process-delta.js"
export type { DeltaFlow, DeltaNode, ProcessDelta } from "./bpmn/process-delta.js"
export {
	writableCondition,
	writableLabel,
	writableMessageLabel,
	writableName,
	writeProcessText,
} from "./bpmn/process-text-writer.js"
export type { WriteProcessTextOptions, WrittenProcessText } from "./bpmn/process-text-writer.js"
export {
	ELEMENT_GROUP_ORDER,
	ELEMENT_TYPE_GROUPS,
	allElementTypes,
	elementTypesInGroup,
} from "./bpmn/element-catalog.js"
export type { ElementTypeGroup } from "./bpmn/element-catalog.js"
export { createFlowElement, retypeElement } from "./bpmn/element-shape.js"
export { applyOperations } from "./bpmn/operations.js"
export type { BpmnOperation } from "./bpmn/operations.js"
export { applyBpmnOperations, reconcileCompact, OperationError } from "./bpmn/full-operations.js"
export type {
	ApplyBpmnOperationsOptions,
	ApplyBpmnOperationsResult,
	OperationProblem,
} from "./bpmn/full-operations.js"
export {
	buildValidationDmn,
	findValidationStructure,
	getValidationInputNames,
	insertValidationStructure,
	removeValidationStructure,
	validationDecisionId,
} from "./bpmn/input-validation.js"
export type {
	InputVariableDef,
	ValidationStructure,
	ValidationVariableType,
} from "./bpmn/input-validation.js"
export { analyzeCamunda7, convertCamunda7 } from "./bpmn/camunda7/migrate.js"
export { convertCamunda8To7 } from "./bpmn/camunda7/export.js"
export type { Camunda8ExportFinding, Camunda8To7Conversion } from "./bpmn/camunda7/export.js"
export type {
	Camunda7Conversion,
	Camunda7ConvertOptions,
	Camunda7Finding,
	Camunda7Report,
	Camunda7Severity,
} from "./bpmn/camunda7/migrate.js"
export { translateJuelToFeel } from "./bpmn/camunda7/juel.js"
export type { JuelToFeelOptions, JuelToFeelResult } from "./bpmn/camunda7/juel.js"
export { exportSvg, exportSvgDetailed } from "./bpmn/svg.js"
export type {
	SvgElementKind,
	SvgExportOptions,
	SvgExportResult,
	SvgGeometry,
	SvgRenderedElement,
	SvgThemeColors,
	SvgWarning,
} from "./bpmn/svg.js"
export { exportDrdSvg, exportDecisionTableSvg } from "./dmn/svg.js"
export type { DecisionTableSvgOptions, DmnSvgOptions } from "./dmn/svg.js"
export {
	buildProcessDocumentation,
	documentationToDocx,
	documentationToHtml,
	documentationToMarkdown,
	renderDocumentationDocx,
	renderDocumentationHtml,
	renderDocumentationMarkdown,
} from "./doc/index.js"
export type {
	DocumentationLink,
	DocumentationOptions,
	DocumentedDecision,
	DocumentedElement,
	DocumentedForm,
	DocumentedFormField,
	DocumentedLane,
	DocumentedMessageFlow,
	DocumentedProcess,
	DocumentedProperty,
	DocxDocumentationOptions,
	ProcessDocumentation,
} from "./doc/index.js"
export type {
	CompactDiagram,
	CompactElement,
	CompactFlow,
	CompactLane,
	CompactMessageFlow,
	CompactNote,
	CompactParticipant,
	CompactProcess,
	ExpandOptions,
} from "./bpmn/compact.js"
export {
	compilePlan,
	extractPlan,
	mergePlan,
	slugify,
	uniqueId,
} from "./plan/index.js"
export type {
	CompilePlanOptions,
	ConnectorApplyResult,
	ConnectorResolver,
	ExtractResult,
	PlanAgentTool,
	PlanAiAgentStep,
	PlanBranch,
	PlanBusinessRuleTaskStep,
	PlanCallActivityStep,
	PlanConnectorRef,
	PlanConnectorStep,
	PlanEndStep,
	PlanErrorBoundary,
	PlanGatewayStep,
	PlanInputVariable,
	PlanProblem,
	PlanRawStep,
	PlanReceiveTaskStep,
	PlanScenario,
	PlanScriptTaskStep,
	PlanSendTaskStep,
	PlanServiceTaskStep,
	PlanStartStep,
	PlanStep,
	PlanSubProcessStep,
	PlanTimerBoundary,
	PlanUserTaskStep,
	PlanWaitStep,
	ProcessPlan,
	SynthResult,
	UnsupportedElement,
} from "./plan/index.js"
export { listSecrets } from "./bpmn/secrets.js"
export type { DiagramSecret } from "./bpmn/secrets.js"
