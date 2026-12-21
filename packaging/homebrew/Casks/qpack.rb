cask "qpack" do
  arch arm: "aarch64", intel: "x64"

  on_arm do
    version "0.2.2"
    sha256 "495ab4f0534178bb7d765dd2dc059ef03179faabcfecc8ee71118ff55ea82dd2"
  end
  on_intel do
    version "0.2.2"
    sha256 "a838f491f2d513c549efc9bfca26383a350ccce3fd4010a36f36d60d2b783f9a"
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
