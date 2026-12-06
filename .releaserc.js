module.exports = {
  tagFormat: "${version}",
  plugins: [
    [
      "@semantic-release/commit-analyzer",
      {
        preset: "conventionalcommits"
      }
    ],
    [
      "@semantic-release/exec",
      {
        generateNotesCmd: "./scripts/generate-release-notes.sh \"${lastRelease.gitTag}\" \"${nextRelease.version}\""
      }
    ],
    "@semantic-release/github"
  ]
}
