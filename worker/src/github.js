const API = "https://api.github.com";

function headers(token) {
  return {
    authorization: `Bearer ${String(token).trim()}`,
    accept: "application/vnd.github+json",
    "x-github-api-version": "2022-11-28",
    "user-agent": "moth-reports-worker",
    "content-type": "application/json",
  };
}

export async function openIssue(env, { title, body, labels }) {
  const res = await fetch(`${API}/repos/${env.GITHUB_REPO}/issues`, {
    method: "POST",
    headers: headers(env.GITHUB_TOKEN),
    body: JSON.stringify({ title, body, labels }),
  });
  if (!res.ok) throw new Error(`github_issue_${res.status} ${(await res.text()).slice(0, 300)}`);
  const json = await res.json();
  return json.number;
}

export async function addComment(env, number, body) {
  const res = await fetch(`${API}/repos/${env.GITHUB_REPO}/issues/${number}/comments`, {
    method: "POST",
    headers: headers(env.GITHUB_TOKEN),
    body: JSON.stringify({ body }),
  });
  if (!res.ok) throw new Error(`github_comment_${res.status}`);
}

export function label(prefix, value) {
  return `${prefix}:${value}`.slice(0, 50);
}
