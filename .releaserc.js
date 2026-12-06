module.exports = {
  tagFormat: process.env.NODE_ENV === 'production' ? "release-${version}" : "stage-${version}",
  plugins: [
    [
      "@semantic-release/commit-analyzer",
      {
        preset: "conventionalcommits"
      }
    ],
    [
      "@semantic-release/release-notes-generator",
      {
        preset: "conventionalcommits"
      }
    ],
    "@semantic-release/github"
  ]
}
