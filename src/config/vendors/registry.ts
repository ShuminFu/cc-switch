/**
 * Shared vendor metadata (CCS-212).
 *
 * Name, links, partner flags, icon and category of every vendor that appears
 * in more than one app's preset list live here once. The per-app preset files
 * (src/config/*ProviderPresets.ts) spread `VENDORS.<id>` into each preset and
 * only declare app-specific fields (endpoints, models, settingsConfig, ...).
 *
 * Changing a sponsor link or partner flag here updates every app at once.
 * tests/config/presetSnapshots.test.ts guards the generated preset arrays.
 */
import { aicodemirror } from "./aicodemirror";
import { aigocode } from "./aigocode";
import { aihubmix } from "./aihubmix";
import { amux } from "./amux";
import { apikeyFun } from "./apikeyFun";
import { apinebula } from "./apinebula";
import { atlascloud } from "./atlascloud";
import { awsBedrock } from "./awsBedrock";
import { baiduQianfanCodingPlan } from "./baiduQianfanCodingPlan";
import { bailian } from "./bailian";
import { bailianForCoding } from "./bailianForCoding";
import { bailing } from "./bailing";
import { byteplus } from "./byteplus";
import { ccsub } from "./ccsub";
import { cherryin } from "./cherryin";
import { claudeapi } from "./claudeapi";
import { claudecn } from "./claudecn";
import { code0 } from "./code0";
import { codex } from "./codex";
import { compshare } from "./compshare";
import { compshareCodingPlan } from "./compshareCodingPlan";
import { crazyrouter } from "./crazyrouter";
import { cubence } from "./cubence";
import { deepseek } from "./deepseek";
import { dmxapi } from "./dmxapi";
import { doubaoseed } from "./doubaoseed";
import { eFlowcode } from "./eFlowcode";
import { etokAi } from "./etokAi";
import { fennoai } from "./fennoai";
import { geminiNative } from "./geminiNative";
import { githubCopilot } from "./githubCopilot";
import { katCoder } from "./katCoder";
import { kimi } from "./kimi";
import { kimiForCoding } from "./kimiForCoding";
import { longcat } from "./longcat";
import { micu } from "./micu";
import { minimax } from "./minimax";
import { minimaxEn } from "./minimaxEn";
import { modelscope } from "./modelscope";
import { nekocode } from "./nekocode";
import { novitaAi } from "./novitaAi";
import { nvidia } from "./nvidia";
import { opencodeGo } from "./opencodeGo";
import { openrouter } from "./openrouter";
import { packycode } from "./packycode";
import { patewayai } from "./patewayai";
import { pipellm } from "./pipellm";
import { qiniu } from "./qiniu";
import { relaxycode } from "./relaxycode";
import { rightcode } from "./rightcode";
import { runapi } from "./runapi";
import { shengsuanyun } from "./shengsuanyun";
import { siliconflow } from "./siliconflow";
import { siliconflowEn } from "./siliconflowEn";
import { sssaicode } from "./sssaicode";
import { stepfunEn } from "./stepfunEn";
import { subrouter } from "./subrouter";
import { sudocode } from "./sudocode";
import { teamorouter } from "./teamorouter";
import { therouter } from "./therouter";
import { unity2Ai } from "./unity2Ai";
import { xiaomiMimo } from "./xiaomiMimo";
import { xiaomiMimoTokenPlanChina } from "./xiaomiMimoTokenPlanChina";
import { zetaapi } from "./zetaapi";
import { zhipuGlm } from "./zhipuGlm";
import { zhipuGlmEn } from "./zhipuGlmEn";
import { huoshan } from "./huoshan";

export const VENDORS = {
  aicodemirror,
  aigocode,
  aihubmix,
  amux,
  apikeyFun,
  apinebula,
  atlascloud,
  awsBedrock,
  baiduQianfanCodingPlan,
  bailian,
  bailianForCoding,
  bailing,
  byteplus,
  ccsub,
  cherryin,
  claudeapi,
  claudecn,
  code0,
  codex,
  compshare,
  compshareCodingPlan,
  crazyrouter,
  cubence,
  deepseek,
  dmxapi,
  doubaoseed,
  eFlowcode,
  etokAi,
  fennoai,
  geminiNative,
  githubCopilot,
  katCoder,
  kimi,
  kimiForCoding,
  longcat,
  micu,
  minimax,
  minimaxEn,
  modelscope,
  nekocode,
  novitaAi,
  nvidia,
  opencodeGo,
  openrouter,
  packycode,
  patewayai,
  pipellm,
  qiniu,
  relaxycode,
  rightcode,
  runapi,
  shengsuanyun,
  siliconflow,
  siliconflowEn,
  sssaicode,
  stepfunEn,
  subrouter,
  sudocode,
  teamorouter,
  therouter,
  unity2Ai,
  xiaomiMimo,
  xiaomiMimoTokenPlanChina,
  zetaapi,
  zhipuGlm,
  zhipuGlmEn,
  huoshan,
};

export type VendorId = keyof typeof VENDORS;
