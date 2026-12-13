export function cargoPackageVersion(cargoToml: string): string | null;
export function checkReleaseVersion(input: {
  tag: string | undefined;
  packageJson: string;
  cargoToml: string;
  tauriConf: string;
}): string[];
