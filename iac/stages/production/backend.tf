terraform {
  cloud {
    # Must match project.tfc_org in confit.toml (backend blocks can't interpolate).
    organization = "krondor-corp"

    workspaces {
      name = "pack-production"
    }
  }
}
