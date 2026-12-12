// Deployment configuration. Nothing here is hard-coded: values come from the
// build environment (see apps/web/.env.example). The GitHub Pages workflow sets
// VITE_REPO_URL from the repository the build runs in.
const repo = (import.meta.env.VITE_REPO_URL as string | undefined)?.trim() || null;
const docs = (import.meta.env.VITE_DOCS_URL as string | undefined)?.trim() || (repo ? `${repo}/tree/main/docs` : null);

export const siteConfig = {
  repoUrl: repo,
  docsUrl: docs,
};
