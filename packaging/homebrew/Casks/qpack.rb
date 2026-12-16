cask "qpack" do
  arch arm: "aarch64", intel: "x64"

  on_arm do
    version "0.2.0"
    sha256 "8336bbbd7c82f19921e6b056f1c4684a983b5d0703b9b22aae4716b20385373d"
  end
  on_intel do
    version "0.2.0"
    sha256 "69852ff367b17dd5ad1933ab5e2b328cebfa7b503cef390cce161476f8050892"
  end

  url "https://qisw.top/qpack/releases/QPack_#{version}_#{arch}_homebrew.zip"
  name "QPack"
  desc "带中文编码检测与智能解压的压缩工具"
  homepage "https://qisw.top/qpack/"

  depends_on macos: :monterey

  app "QPack.app"

  zap trash: [
    "~/Library/Application Support/com.qpack.app",
    "~/Library/Preferences/com.qpack.app.plist",
    "~/Library/Caches/com.qpack.app",
    "~/Library/Services/使用 QPack 智能解压.workflow",
    "~/Library/Services/使用 QPack 快速压缩.workflow",
  ]
end
